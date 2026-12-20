//! The fake cloud home's desktop, as a UI's desktop screen sees it.

use super::*;
use crate::{
    desktop_screen::{DesktopScreen, DesktopScreenEvent, FRAME_EVERY},
    desktop_view::{DesktopClosed, DesktopStep},
    view::HomeKind,
};

/// Waits for the session, then opens the screen of the cloud home's
/// desktop.
async fn open_screen(client: &Client) -> DesktopScreen {
    let mut ui = Ui::new(client);
    ui.until("ready", ready).await;
    let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
    client.desktop_screen(&cloud.expect("A cloud home").id)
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
