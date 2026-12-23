//! The fake cloud home's desktop, as a UI's desktop screen sees it.

use super::*;
use crate::{
    desktop_screen::{DesktopScreen, DesktopScreenEvent, FRAME_EVERY},
    desktop_view::{DesktopClosed, DesktopStep, DesktopView, DesktopViewEvent},
    view::HomeKind,
};

/// Waits for the session: its cloud home's id.
async fn cloud_home(client: &Client) -> String {
    let mut ui = Ui::new(client);
    ui.until("ready", ready).await;
    let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
    cloud.expect("A cloud home").id.clone()
}

/// Waits for the session, then opens the screen of the cloud home's
/// desktop.
async fn open_screen(client: &Client) -> DesktopScreen {
    client.desktop_screen(&cloud_home(client).await)
}

async fn next(screen: &DesktopScreen) -> DesktopScreenEvent {
    let next = timeout(Duration::from_secs(60), screen.next());
    next.await.expect("An event")
}

/// Waits for the screen's first event that `wanted` takes; panics if the
/// screen closes first.
async fn until(
    screen: &DesktopScreen,
    wanted: impl Fn(&DesktopScreenEvent) -> bool,
) {
    loop {
        match next(screen).await {
            event if wanted(&event) => return,
            event @ DesktopScreenEvent::Closed { .. } => panic!("{event:?}"),
            _ => (),
        }
    }
}

/// In `desktop_shown`, the desktop wakes and shows the screen it recorded
/// from a real Xvnc, drawn by the client's decoder as the recording's PNG
/// shows it, then stays still.
#[tokio::test(start_paused = true)]
async fn shows_a_recorded_screen() {
    let client = client(Scenario::DesktopShown);
    let screen = open_screen(&client).await;
    let open = DesktopScreenEvent::Step {
        step: DesktopStep::Open,
    };
    until(&screen, |event| *event == open).await;

    // The fake's wake follows the test's paused clock, but the screen
    // spaces its frames by the platform's clock, the wall clock here. The
    // paused clock would race ahead of it while the screen waits, so the
    // test's clock runs from the screen's opening on.
    tokio::time::resume();
    let png = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/rfb/first_frame.png");
    let png = image::open(png).unwrap().to_rgba8();
    until(&screen, |event| {
        matches!(event, DesktopScreenEvent::Frame { pixels, .. }
            if pixels == png.as_raw())
    })
    .await;
    let still = timeout(FRAME_EVERY * 3, screen.next()).await;
    assert!(still.is_err(), "{still:?}");
}

/// In `desktop_shown`, a client that reads ServerInit whole, the
/// desktop's name included, before it answers, as the web's noVNC does,
/// gets the recording's first update.
#[tokio::test(start_paused = true)]
async fn serves_a_client_that_reads_the_name_first() {
    let client = client(Scenario::DesktopShown);
    let view = client.desktop_view(&cloud_home(&client).await);
    let mut novnc = NoVnc {
        view,
        held: Vec::new(),
    };

    novnc.greet().await;
    assert_eq!(novnc.read(1).await, [0]);
}

/// In any other scenario, the fake has no desktop.
#[tokio::test(start_paused = true)]
async fn has_no_desktop_otherwise() {
    let client = client(Scenario::SignedIn);
    let screen = open_screen(&client).await;
    let closed = loop {
        if let DesktopScreenEvent::Closed { cause, why } = next(&screen).await {
            break (cause, why);
        }
    };
    let why = "The fake has no desktop.".to_owned();
    assert_eq!(closed, (DesktopClosed::Failed, why));
}

/// A client of a desktop view's stream that reads each of the server's
/// messages whole before it answers, as the web's noVNC does.
pub(super) struct NoVnc {
    pub(super) view: DesktopView,
    /// What came of the stream that isn't read yet.
    pub(super) held: Vec<u8>,
}

impl NoVnc {
    pub(super) async fn greet(&mut self) {
        let version = self.read(12).await;
        self.view.send(&version);
        let types = self.read(1).await[0];
        self.read(usize::from(types)).await;
        // The security type None, then a shared ClientInit.
        self.view.send(&[1]);
        self.read(4).await;
        self.view.send(&[1]);
        let init = self.read(24).await;
        let name = u32::from_be_bytes(init[20..24].try_into().unwrap());
        self.read(usize::try_from(name).unwrap()).await;

        // A FramebufferUpdateRequest of the whole screen, whose width and
        // height start ServerInit, gets a FramebufferUpdate.
        let request = [&[3, 0, 0, 0, 0, 0][..], &init[..4]].concat();
        self.view.send(&request);
    }

    /// The stream's next `n` bytes, once they came.
    pub(super) async fn read(&mut self, n: usize) -> Vec<u8> {
        while self.held.len() < n {
            let next = timeout(Duration::from_secs(60), self.view.next());
            match next.await.expect("More of the stream") {
                DesktopViewEvent::Data { data } => self.held.extend(data),
                DesktopViewEvent::Step { .. } => (),
                event @ DesktopViewEvent::Closed { .. } => panic!("{event:?}"),
            }
        }
        self.held.drain(..n).collect()
    }
}
