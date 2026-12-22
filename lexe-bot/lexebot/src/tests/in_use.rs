//! Whether a home is in use, which a cloud home says as it comes into use
//! and each minute after.

use std::time::Instant;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_cloud_browser::fake::{Site, node};
use serde_json::Value;

use super::{chat_only::vouch, *};
use crate::{browser::computer::fake_browser, in_use::InUse};

/// A cloud home is in use while a turn runs, but not at its gate, and for
/// a while after a device's request; it says it is busy only then, and
/// that it works while the turn runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_is_busy_while_in_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![Step::Wait], vec![gated("c1", "ls")]];
    let (running, scripted) = world.start(scripts).await;
    let home = running.home.clone();
    let later = || Instant::now() + InUse::PERSON_WINDOW;
    let busy = |at| {
        let home = home.clone();
        async move { home.report_busy(at).await }
    };
    busy(Instant::now()).await;
    assert!(world.backend.busy().is_empty());

    // A turn runs, past a device's request's while. The home is in use
    // just before the turn takes stops, which it does once the harness has
    // the turn.
    let chat = chat_id();
    world.new_chat(chat, "hi");
    world
        .until("a turn", |_| {
            let taken = !scripted.turns().is_empty();
            (taken && home.in_use.at(later())).then_some(())
        })
        .await;
    busy(later()).await;
    let reports = world.backend.busy_reports();
    let report = reports.iter().rfind(|report| report.home == world.home);
    assert_eq!(report.unwrap().working, Some(true));

    // Done, the request's while is left.
    home.stop(chat, None);
    world
        .until("its end", |_| (!home.in_use.at(later())).then_some(()))
        .await;
    assert!(home.in_use.at(Instant::now()));

    // A turn at its gate doesn't run.
    world.send(chat, "go on");
    world
        .until("the gate", |model| {
            let gated = path(model, &chat).last()? == "call c1 (gated)";
            (gated && !home.in_use.at(later())).then_some(())
        })
        .await;
    running.stop().await;
}

/// A cloud home says it is busy as soon as it comes into use, with no
/// check, which tests make an hour apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_says_at_once_that_it_is_busy() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    world.new_chat(chat_id(), "hi");
    world
        .until("a busy report", |_| {
            (world.backend.busy() == [world.home]).then_some(())
        })
        .await;
    running.stop().await;
}

/// A device's request waiting as the home starts, as the one whose wake
/// started it, puts it in use for a while after its turn, which the home
/// says at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waiting_at_start_puts_the_home_in_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let home = running.home.clone();
    world
        .until("a busy report", |_| {
            world.backend.busy().contains(&world.home).then_some(())
        })
        .await;
    world.answered(new).await;
    let later = Instant::now() + Duration::from_secs(60);
    assert!(home.in_use.at(later));
    running.stop().await;
}

/// A device's request that no lane has taken is work, which the home says
/// at once: here a new chat, whose turn a home without a computer runs only
/// once a device vouches for its log. Once its turn is answered, the home
/// works no more.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_no_lane_took_is_work() {
    let mut world = World::without_computer().await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let home = running.home.clone();
    let new = world.new_chat(chat_id(), "hi");
    let report = world
        .until("a busy report", |_| world.backend.busy_reports().pop())
        .await;
    assert_eq!(report.working, Some(true));
    assert!(home.in_use.working(Instant::now()));

    vouch(&running, None);
    world.answered(new).await;
    world
        .until("its end", |_| {
            (!home.in_use.working(Instant::now())).then_some(())
        })
        .await;
    running.stop().await;
}

/// A turn's lane takes its request off the home's work: at its gate, with
/// its request still open, the home doesn't work, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_turns_lane_takes_its_request_off_the_work() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![gated("c1", "ls")]]).await;
    let home = running.home.clone();
    let chat = chat_id();
    let new = world.new_chat(chat, "list my files");
    world
        .until("the gate", |model| {
            let gated = path(model, &chat).last()? == "call c1 (gated)";
            let idle = !home.in_use.working(Instant::now());
            (gated && idle).then_some(())
        })
        .await;
    let model = world.model();
    assert!(model.pending(&world.home).any(|pending| pending.re == new));

    // The minute's report says it doesn't work.
    home.report_busy(Instant::now() + InUse::REPORT_EVERY).await;
    let reports = world.backend.busy_reports();
    assert_eq!(reports.last().unwrap().working, Some(false));
    running.stop().await;
}

/// A turn waiting at its gate is no work, as before: here at its second,
/// after a device's approval of its first, which its lane took with the
/// turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_at_its_gate_is_no_work() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![gated("c1", "ls")], vec![gated("c2", "ls")]];
    let (running, _) = world.start(scripts).await;
    let home = running.home.clone();
    let chat = chat_id();
    world.new_chat(chat, "list my files");
    let gate = |name: &'static str| {
        let home = home.clone();
        move |model: &Model| {
            let gated = path(model, &chat).last()? == name;
            let idle = !home.in_use.working(Instant::now());
            (gated && idle).then(|| head(model, &chat)).flatten()
        }
    };
    let call = world.until("the first gate", gate("call c1 (gated)")).await;
    world.approve(chat, call, true);
    world
        .until("the second gate", gate("call c2 (gated)"))
        .await;
    running.stop().await;
}

/// A press that pays waiting for its answer is work, which the home says,
/// as nobody may be there yet to give it, until its answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_that_pays_is_work_until_its_answer() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    let url = "https://shop.example/checkout";
    let nodes = vec![
        node(1, "RootWebArea", "Checkout", &[2]),
        node(2, "button", "Place order", &[]),
    ];
    let checkout = Site {
        title: "Checkout".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, checkout);
    let open = format!(r#"{{"url": "{url}"}}"#);
    let click = r#"{"ref": "e1", "element": "Place order", "pays": true,
                    "settles": "One plush quokka"}"#;
    let replies = vec![
        Reply::calls("", &[("o1", "browser_open", &open)]),
        Reply::calls("", &[("c1", "browser_click", click)]),
        Reply::text("Not ordered"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let home = running.home.clone();
    let chat = chat_id();
    world.new_chat(chat, "Order the quokka");
    let call = world
        .until("the card", |model| model.awaited(&chat).cloned())
        .await;

    // Once its turn is over.
    Watcher::new(&running, chat)
        .until_run(RunState::WaitingApproval)
        .await;
    assert!(home.in_use.working(Instant::now()));
    home.report_busy(Instant::now() + InUse::REPORT_EVERY).await;
    let reports = world.backend.busy_reports();
    assert_eq!(reports.last().unwrap().working, Some(true));

    // A signed denial.
    let Payload::ToolCall { name, input, .. } = &call.payload else {
        panic!("{call:?}");
    };
    let message = Request::approval_message(&call.id, false, name, input);
    let sig = Some(world.account.account_key().sign_raw(&message));
    let deny = Request::Approve {
        call: call.id,
        allow: false,
        sig,
    };
    world.request(Some(chat), deny);
    world
        .until("its end", |model| {
            let ended = path(model, &chat).last()? == "assistant: Not ordered";
            let idle = !home.in_use.working(Instant::now());
            (ended && idle).then_some(())
        })
        .await;
    running.stop().await;
}

/// A busy report the backend refuses is made again at the next check; one
/// it takes isn't, for a minute.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_busy_report_is_made_again() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    let home = running.home.clone();
    world.new_chat(chat_id(), "hi");
    // The report as the home came into use, once the home has noted it.
    world
        .until("a busy report", |_| {
            let noted = !home.in_use.report_due(Instant::now());
            (noted && world.backend.busy() == [world.home]).then_some(())
        })
        .await;
    let t = Instant::now() + InUse::REPORT_EVERY;
    let check = |secs| t + Duration::from_secs(secs);

    world.backend.refuse_busy(1);
    home.report_busy(check(0)).await;
    assert_eq!(world.backend.busy(), [world.home]);
    home.report_busy(check(10)).await;
    assert_eq!(world.backend.busy(), [world.home; 2]);
    home.report_busy(check(20)).await;
    assert_eq!(world.backend.busy(), [world.home; 2]);
    running.stop().await;
}

/// A machine home is in use as a cloud home is, but never says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_never_says_it_is_busy() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    let home = running.home.clone();
    world.new_chat(chat_id(), "hi");
    world
        .until("a turn", |_| home.in_use.at(Instant::now()).then_some(()))
        .await;
    home.report_busy(Instant::now()).await;
    assert!(world.backend.busy().is_empty());
    running.stop().await;
}
