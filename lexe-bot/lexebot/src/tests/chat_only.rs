//! A cloud home started without a computer, as on lexe.bot's free plan. It
//! writes once a device's mark lets it, checks every device's mark against
//! all it read, offers the model no tool that needs a computer, and
//! refuses what only a computer serves.

use lexe_bot_agent::test_utils::endpoint::{Reply, ScriptedEndpoint};
use lexe_bot_core::{
    log::Body,
    session::{FilesOutcome, SeenMark, ToHome},
};

use super::{
    memory::system,
    rollback::status,
    sessions::{RelayClient, device_key},
    *,
};
use crate::{
    files::NO_FILES,
    log::HomeLog,
    test_utils::{self, site::FakeSite},
};

/// Tells the home how far a device read the log, as its `seen` does.
pub(super) fn vouch(running: &Running, read: Option<SeenMark>) {
    let (_, client) = status(running);
    running.home.take(client, ToHome::Seen { read });
}

/// A home without a computer writes nothing, a request's turn included,
/// until a device's mark lets it, here a device with nothing to give, as a
/// new one does. Then the turn runs. The home keeps no mark, and so waits
/// on no computer.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_without_a_computer_writes_nothing_until_a_device_vouches() {
    let mut world = World::without_computer().await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    assert!(running.home.marks.is_none());
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let records = world.backend.log().len();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(world.backend.log().len(), records);
    assert!(!running.home.log.is_checked());

    vouch(&running, None);
    world.answered(new).await;
    world.path_is(chat, &["user: hi", "assistant: Hello"]).await;
    running.stop().await;
}

/// A client older than `seen`, whose auth doesn't say it sends one, leaves
/// the home's gate shut: only a device that says it has nothing to give
/// lets the home write with nothing compared.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_client_leaves_the_gate_shut() {
    let mut world = World::without_computer().await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let mut older = RelayClient::connect(&world, device_key()).await;
    let status = |message: &ToClient| {
        matches!(message, ToClient::Status { .. }).then_some(())
    };
    older.message(status).await;
    let new = world.new_chat(chat_id(), "hi");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!running.home.log.is_checked());

    vouch(&running, None);
    world.answered(new).await;
    running.stop().await;
}

/// A device whose mark is of an early record, and which comes late in the
/// run, after another device let the home write, is checked against all
/// the home read: here that record changed since the device read it,
/// which halts the home.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_device_is_checked_against_the_whole_run() {
    let mut world = World::without_computer().await;
    for _ in 0..3 {
        let chat = chat_id();
        world.device.write(&world.backend, Body::Delete { chat });
    }
    // The first record after the home's own.
    let mark = test_utils::seen(&world.backend, &world.account, 2);
    let (_, changed) = world.device.seal(Body::Delete { chat: chat_id() });
    world.backend.replace(2, changed);

    let (running, _) = world.start(Vec::new()).await;
    vouch(&running, None);
    world.prompt_saved(&running).await;
    assert_eq!(running.home.log.halted(), None);
    vouch(&running, Some(mark));
    let log = &running.home.log;
    let halted = world.until("the halt", |_| log.halted()).await;
    assert_eq!(halted, HomeLog::DIFFERS_FROM_A_DEVICE);
    running.stop().await;
}

/// Two devices, one of which read more of the log than the server now
/// serves: the other's mark lets the home write on the cut log, and the
/// first's, once it comes, halts the home, which wrote other records where
/// that device had read.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_that_saw_more_halts_the_home() {
    let mut world = World::without_computer().await;
    let delete = || Body::Delete { chat: chat_id() };
    for _ in 0..2 {
        world.device.write(&world.backend, delete());
    }
    let phone = test_utils::seen(&world.backend, &world.account, 2);
    for _ in 0..2 {
        world.device.write(&world.backend, delete());
    }
    let laptop = test_utils::seen(&world.backend, &world.account, 4);
    world.backend.truncate(2);

    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    vouch(&running, Some(phone));
    let mut phone_device = Device::new(&world.account);
    let new = world.asks(
        None,
        Request::NewChat {
            chat: chat_id(),
            text: "hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    let new = phone_device.write(&world.backend, new);
    world.answered(new).await;
    assert!(world.backend.log().len() > 4);
    assert_eq!(running.home.log.halted(), None);

    vouch(&running, Some(laptop));
    let log = &running.home.log;
    let halted = world.until("the halt", |_| log.halted()).await;
    assert_eq!(halted, HomeLog::DIFFERS_FROM_A_DEVICE);
    running.stop().await;
}

/// A home without a computer says so in its status, which shows no
/// computer, disk, files or Trash for the whole run, and it refuses a file
/// message with words.
#[tokio::test(flavor = "multi_thread")]
async fn status_says_no_computer() {
    let world = World::without_computer().await;
    let (running, _) = world.start(Vec::new()).await;
    vouch(&running, None);
    world.prompt_saved(&running).await;
    let (status, _) = status(&running);
    let ToClient::Status {
        computer,
        disk,
        changes_files,
        checks_writes,
        watches_files,
        has_trash,
        sets_secret_uses,
        sets_effort,
        no_computer,
        ..
    } = status
    else {
        panic!("Not a status");
    };
    assert_eq!(computer, ComputerState::Absent);
    assert_eq!(disk, None);
    assert!(!changes_files && !checks_writes);
    assert!(!watches_files && !has_trash);
    assert!(sets_secret_uses && sets_effort && no_computer);

    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let client = running.home.hub.connect(tx);
    let list = ToHome::ListFiles {
        request: 7,
        path: String::new(),
        after: None,
    };
    running.home.take(client, list);
    let listed = async {
        loop {
            let (_, message) = rx.recv().await.expect("Connected");
            if let Outbound::Session(ToClient::Files {
                request: 7,
                outcome,
            }) = message
            {
                return outcome;
            }
        }
    };
    let outcome = tokio::time::timeout(PATIENCE, listed).await.unwrap();
    let why = NO_FILES.to_owned();
    assert_eq!(outcome, FilesOutcome::Failed { why });
    running.stop().await;
}

/// A home without a computer offers the model no tool that needs one, opens
/// its prompt with the words for that, and says its routines run only
/// while the user has lexe.bot open.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_without_a_computer_offers_no_computer_tool() {
    let mut world = World::without_computer().await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Hello")]).await;
    let running = world.start_tapped(&endpoint).await;
    vouch(&running, None);
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    let requests = endpoint.requests();
    let request = &requests[0];
    let declared = |name: &str| {
        let mut tools = request["tools"].as_array().unwrap().iter();
        tools.find(|tool| tool["function"]["name"] == name)
    };
    let needs_computer = [
        "read",
        "shell",
        "edit",
        "write",
        "search",
        "list",
        "save_attachment",
        "save_cloud_file",
        "upload_cloud_file",
        "browser_open",
    ];
    for name in needs_computer {
        assert_eq!(declared(name), None, "{name}");
    }
    let offered = [
        "ask_user",
        "read_page",
        "show_pictures",
        "show_products",
        "show_places",
        "show_order",
        "offer_connection",
        "remember",
    ];
    for name in offered {
        assert!(declared(name).is_some(), "{name}");
    }
    assert!(declared("search_mail").is_none());
    let routine = declared("create_routine").unwrap();
    let description = routine["function"]["description"].as_str().unwrap();
    let attended = "Schedule a prompt to run later, once or repeatedly, \
                    while the user has lexe.bot open;";
    assert!(description.starts_with(attended), "{description}");
    let opening = "You are lexe.bot, an assistant. You search the web";
    let system = system(request);
    assert!(system.starts_with(opening), "{system}");
    assert!(!system.contains("<computer>"));
    running.stop().await;
}

/// A home without a computer reads a page from the host. The test's site
/// stands in for every site.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_without_a_computer_reads_pages_from_the_host() {
    let mut world = World::without_computer().await;
    let site = FakeSite::start().await;
    let read = ("p1", "read_page", r#"{"url": "http://example.com/"}"#);
    let replies = [Reply::calls("", &[read]), Reply::text("Read")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let reach = Reach::Local(site.addr);
    let running = world.start_reaching(&endpoint, reach).await;
    vouch(&running, None);
    let chat = chat_id();
    world.new_chat(chat, "Read it");
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Read").then_some(shown)
        })
        .await;
    let result = shown.iter().find(|node| node.starts_with("result p1: "));
    let result = result.expect("A result");
    assert!(result.contains("You sent"), "{result}");
    assert_eq!(site.got().len(), 1);
    running.stop().await;
}
