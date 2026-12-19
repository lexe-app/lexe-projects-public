//! A device tells a cloud home how far it read the log, which the home
//! checks against what it read. On a paid home, a device's mark halts the
//! home but never lets it write, and the home's tools wait for it to read
//! as far as each device did.

use lexe_bot_core::{
    api::BotErrorKind,
    log::{Body, HomeKind},
    session::{SeenMark, ToHome},
};
use reqwest::StatusCode;

use super::{
    rollback::{a_cloud_turn, status},
    *,
};
use crate::{log::HomeLog, test_utils};

/// Before its computer answers, a paid home writes nothing on a device's
/// mark that matches what it read, and halts on one of a log cut back, or
/// cut back and regrown, since the device read it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_halts_a_paid_home_but_never_opens_it() {
    let cases = [
        (0, 0, None),
        (1, 0, Some(HomeLog::SHORTER_THAN_A_DEVICE)),
        (1, 1, Some(HomeLog::DIFFERS_FROM_A_DEVICE)),
    ];
    for (cut, regrown, halts) in cases {
        let mut world = World::new(HomeKind::Cloud).await;
        a_cloud_turn(&mut world).await;
        let read = world.backend.log().len();
        let mark =
            test_utils::seen(&world.backend, &world.account, read as u64);
        world.backend.truncate(read - cut);
        for _ in 0..regrown {
            let chat = chat_id();
            world.device.write(&world.backend, Body::Delete { chat });
        }
        let records = world.backend.log().len();
        world.computer.set_state(ComputerState::Starting);

        let (running, _) = world.start(Vec::new()).await;
        let (_, client) = status(&running);
        running.home.take(client, ToHome::Seen { read: Some(mark) });
        let log = &running.home.log;
        match halts {
            Some(why) =>
                assert_eq!(world.until("the halt", |_| log.halted()).await, why),
            None => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                assert_eq!(log.halted(), None);
            }
        }
        assert!(!log.is_checked());
        running.stop().await;
        assert_eq!(world.backend.log().len(), records);
    }
}

/// A tool waits while a device's mark waits for the home to read as far,
/// here through reads refused, which show the log as unavailable. Once
/// reads go through, the log ends before the mark, which halts the home,
/// and the tool never runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_waits_for_a_devices_mark() {
    let mut world = World::new(HomeKind::Cloud).await;
    let script = vec![exec("c1", "echo hi"), say("Done")];
    let (running, _) = world.start(vec![script]).await;
    world.prompt_saved(&running).await;
    let failing = StatusCode::SERVICE_UNAVAILABLE;
    world.backend.refuse_reads(0, failing, BotErrorKind::Server);
    let end = world.backend.log().len() as u64;
    let mark = test_utils::seen(&world.backend, &world.account, end);
    let past = SeenMark {
        seq: end + 1000,
        ..mark
    };
    let (_, client) = status(&running);
    running.home.take(client, ToHome::Seen { read: Some(past) });

    let c = chat_id();
    world.new_chat(c, "hi");
    world.path_is(c, &["user: hi", "call c1"]).await;
    tokio::time::sleep(HomeLog::PATIENCE * 2).await;
    let log = &running.home.log;
    assert!(log.unavailable().is_some());
    assert_eq!(log.halted(), None);
    assert!(world.computer.execs().is_empty());

    world.backend.let_reads_through();
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::SHORTER_THAN_A_DEVICE);
    running.stop().await;
    assert!(world.computer.execs().is_empty());
}
