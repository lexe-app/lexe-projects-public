//! A cloud home has its browser close each deleted chat's tab for good: as
//! the delete comes, or after its start for a chat deleted while it was
//! down. It touches no other chat's tab, nor a tab a fork shares, and
//! calls again a forget that failed. A machine home has no browser.

use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use lexe_bot_agent::{computer::ComputerError, test_utils::endpoint::Reply};
use lexe_cloud_browser::{
    driver::Driver,
    fake::{FakeBrowser, Site, node},
};
use serde_json::Value;

use super::*;
use crate::browser::computer::fake_browser;

const A: &str = "https://a.example/";
const B: &str = "https://b.example/";
/// Where the browser says which port its DevTools are on.
const PORT_FILE: &str = ".local/share/lexe-bot/browser/DevToolsActivePort";

/// A chat with a tab, deleted while the home runs, has it closed, and no
/// other chat's tab is touched: a deleted chat with none costs a look at
/// the tabs, and a deleted fork, whose chat lives, nothing, as they share
/// a tab.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_chats_tab_closes_and_no_other() {
    let (mut world, browser) = cloud_world().await;
    let replies = [open(A), open(B), vec![Reply::text("Hello")], list()];
    let endpoint = ScriptedEndpoint::start(replies.concat()).await;
    let running = world.start_tapped(&endpoint).await;
    let (a, b, none) = (chat_id(), chat_id(), chat_id());
    turn(&mut world, a, "Open a", "Opened").await;
    turn(&mut world, b, "Open b", "Opened").await;
    turn(&mut world, none, "Hi", "Hello").await;
    let fork = chat_id();
    let forked = world.request(
        None,
        Request::Fork {
            chat: fork,
            from_chat: b,
            head: head(&world.model(), &b),
        },
    );
    world.answered(forked).await;

    let before = browser.methods().len();
    delete(&mut world, fork);
    delete(&mut world, none);
    world.read_by(&running).await;
    world
        .until("the look", |_| {
            (browser.methods().len() >= before + 3).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(browser.methods()[before..], ["Target.getTargets"; 3]);

    delete(&mut world, a);
    world
        .until("the close", |_| (closes(&browser) == 1).then_some(()))
        .await;
    let listed = world.send(b, "List the tabs");
    world.answered(listed).await;
    let tabs = tabs_listed(&world.model(), &b);
    assert!(tabs.contains("b.example"), "{tabs}");
    assert!(!tabs.contains("a.example"), "{tabs}");
    assert_eq!(closes(&browser), 1);
    running.stop().await;
}

/// A chat deleted while the home was down has its tab closed after the
/// start, before another chat's call starts the browser: that chat, whose
/// turn waited at the start, lists its own tab alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_deleted_while_down_has_its_tab_closed_first() {
    let (mut world, browser) = cloud_world().await;
    let replies = [open(A), open(B), list()];
    let endpoint = ScriptedEndpoint::start(replies.concat()).await;
    let running = world.start_tapped(&endpoint).await;
    let (a, b) = (chat_id(), chat_id());
    turn(&mut world, a, "Open a", "Opened").await;
    turn(&mut world, b, "Open b", "Opened").await;
    running.stop().await;

    // The computer slept, which killed the browser.
    browser.die();
    delete(&mut world, a);
    let listed = world.send(b, "List the tabs");
    let running = world.start_tapped(&endpoint).await;
    world.answered(listed).await;
    let tabs = tabs_listed(&world.model(), &b);
    assert!(tabs.contains("b.example"), "{tabs}");
    assert!(!tabs.contains("a.example"), "{tabs}");
    assert_eq!(closes(&browser), 1);
    running.stop().await;
}

/// A forget that fails, as while the computer refuses to keep the file of
/// tabs, is called again until it settles, and not after.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_forget_is_called_again_until_it_settles() {
    let (mut world, browser) = cloud_world().await;
    let endpoint = ScriptedEndpoint::start(open(A)).await;
    let running = world.start_tapped(&endpoint).await;
    let a = chat_id();
    turn(&mut world, a, "Open a", "Opened").await;

    // Each call looks at the tabs three times, then fails to keep them.
    let looks = || {
        let methods = browser.methods();
        methods.iter().filter(|m| *m == "Target.getTargets").count()
    };
    let before = looks();
    let full = ComputerError::Other("No space left on device".to_owned());
    world.computer.refuse_writes(Some(full));
    delete(&mut world, a);
    world
        .until("a second call", |_| (looks() >= before + 6).then_some(()))
        .await;
    assert_eq!(closes(&browser), 0);

    world.computer.refuse_writes(None);
    world
        .until("the close", |_| (closes(&browser) == 1).then_some(()))
        .await;
    // It ends once the browser had time to save its session without the
    // tab; then neither a wait nor a change of the log calls it again.
    tokio::time::sleep(Driver::SAVING + Duration::from_secs(1)).await;
    let settled = looks();
    delete(&mut world, chat_id());
    world.read_by(&running).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(looks(), settled);
    assert_eq!(closes(&browser), 1);
    running.stop().await;
}

/// With the browser away, as after the computer slept, forgetting a
/// deleted chat with no tab starts no browser and sends it nothing: each
/// call tries the port the browser last named, once a run, and the run's
/// first call writes back the file of tabs it read.
#[tokio::test(flavor = "multi_thread")]
async fn forgetting_a_chat_with_no_tab_tries_the_port_once() {
    let (mut world, browser) = cloud_world().await;
    let replies = [open(A), vec![Reply::text("Hello"), Reply::text("Hello")]];
    let endpoint = ScriptedEndpoint::start(replies.concat()).await;
    let running = world.start_tapped(&endpoint).await;
    let (a, b, c) = (chat_id(), chat_id(), chat_id());
    turn(&mut world, a, "Open a", "Opened").await;
    turn(&mut world, b, "Hi", "Hello").await;
    turn(&mut world, c, "Hi", "Hello").await;
    running.stop().await;

    // The browser's port file outlives it.
    let port = browser.port().expect("Runs");
    browser.die();
    plant_port_file(&world, port).await;
    let tries = count_tries(&world);
    delete(&mut world, b);
    delete(&mut world, c);
    let starts = browser.starts();
    let methods = browser.methods().len();
    let writes = world.computer.writes();

    let running = world.start_tapped(&endpoint).await;
    world
        .until("a try for each", |_| {
            (tries.load(Ordering::SeqCst) >= 2).then_some(())
        })
        .await;
    delete(&mut world, chat_id());
    world.read_by(&running).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(tries.load(Ordering::SeqCst), 2);
    assert_eq!(browser.starts(), starts);
    assert_eq!(browser.methods().len(), methods);
    assert_eq!(world.computer.writes(), writes + 1);
    running.stop().await;
}

/// A chat deleted while its browser call waits for a page has the call
/// ended with its turn, and its tab closed without waiting for the page.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_deleted_during_its_call_has_its_tab_closed() {
    let (mut world, browser) = cloud_world().await;
    browser.stall(A);
    let endpoint = ScriptedEndpoint::start(open(A)).await;
    let running = world.start_tapped(&endpoint).await;
    let a = chat_id();
    world.new_chat(a, "Open a");
    world
        .until("the page asked for", |_| {
            let methods = browser.methods();
            methods.iter().any(|m| m == "Page.navigate").then_some(())
        })
        .await;

    // The page would take 15 seconds, past the world's patience.
    delete(&mut world, a);
    world
        .until("the close", |_| (closes(&browser) == 1).then_some(()))
        .await;
    running.stop().await;
}

/// A machine home has no browser, so it tries no browser's port for a
/// deleted chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_forgets_no_tab() {
    let mut world = World::new(HomeKind::Machine).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    plant_port_file(&world, 9222).await;
    let tries = count_tries(&world);
    let endpoint = ScriptedEndpoint::start([Reply::text("Hello")]).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    turn(&mut world, chat, "Hi", "Hello").await;

    delete(&mut world, chat);
    world.read_by(&running).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(tries.load(Ordering::SeqCst), 0);
    assert_eq!(browser.starts(), 0);
    running.stop().await;
}

/// A cloud home's world, whose computer runs a fake browser that serves
/// pages at [`A`] and [`B`].
async fn cloud_world() -> (World, FakeBrowser) {
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    browser.serve(A, page("A"));
    browser.serve(B, page("B"));
    (world, browser)
}

/// The model's replies in a turn that opens `url`.
fn open(url: &str) -> Vec<Reply> {
    let input = format!(r#"{{"url": "{url}"}}"#);
    let call = Reply::calls("", &[("o1", "browser_open", &input)]);
    vec![call, Reply::text("Opened")]
}

/// The model's replies in a turn that lists the tabs.
fn list() -> Vec<Reply> {
    let call = Reply::calls("", &[("t1", "browser_tabs", "{}")]);
    vec![call, Reply::text("Listed")]
}

/// Starts `chat` with `text`, and waits until its turn ends in `reply`.
async fn turn(world: &mut World, chat: ChatId, text: &str, reply: &str) {
    world.new_chat(chat, text);
    let last = format!("assistant: {reply}");
    world
        .until(&last, |model| {
            (*path(model, &chat).last()? == last).then_some(())
        })
        .await;
}

/// Deletes `chat`, as a device does.
fn delete(world: &mut World, chat: ChatId) {
    world.device.write(&world.backend, Body::Delete { chat });
}

/// How many tabs the browser was told to close.
fn closes(browser: &FakeBrowser) -> usize {
    browser.sent("Target.closeTarget").len()
}

/// The tabs that `chat`'s call `t1` listed.
fn tabs_listed(model: &Model, chat: &ChatId) -> String {
    let path = path(model, chat);
    let listed = path
        .into_iter()
        .find(|node| node.starts_with("result t1: "));
    listed.expect("Listed")
}

/// Writes the browser's `DevToolsActivePort` naming `port`, as a browser
/// leaves it when it dies.
async fn plant_port_file(world: &World, port: u16) {
    let port_file = FakeBrowser::port_file(port);
    let path = Path::new(PORT_FILE);
    world
        .computer
        .write(path, port_file.as_bytes())
        .await
        .unwrap();
}

/// Has each connection to a port of the world's computer refused, and
/// counted.
fn count_tries(world: &World) -> Arc<AtomicUsize> {
    let tries = Arc::new(AtomicUsize::new(0));
    let trying = tries.clone();
    world.computer.on_connect(move |_| {
        trying.fetch_add(1, Ordering::SeqCst);
        Err(ComputerError::Other("Connection refused".to_owned()))
    });
    tries
}

/// A page titled `title`.
fn page(title: &str) -> Site {
    let nodes = vec![node(1, "RootWebArea", title, &[])];
    Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    }
}
