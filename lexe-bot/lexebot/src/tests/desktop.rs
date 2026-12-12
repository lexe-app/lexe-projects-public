//! A person's control of a cloud home's desktop holds the agent's browser
//! calls, and nothing else; a machine home ignores it.

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{browser::WAITING, session::ToHome};
use lexe_cloud_browser::fake::{Site, node};
use serde_json::Value;

use super::*;
use crate::browser::computer::fake_browser;

const URL: &str = "https://example.com/";

/// While devices hold the desktop, the agent's browser call waits, saying
/// so, and its other tools run on. The call goes on once each device has
/// given it back or gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_browser_call_waits_while_the_desktop_is_held() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    browser.serve(URL, page());
    let calls = [
        ("l1", "list", r#"{"path": "."}"#.to_owned()),
        ("o1", "browser_open", format!(r#"{{"url": "{URL}"}}"#)),
    ];
    let replies = calls
        .iter()
        .map(|(id, name, input)| Reply::calls("", &[(*id, *name, input)]))
        .chain([Reply::text("Opened")]);
    let endpoint = ScriptedEndpoint::start(replies.collect::<Vec<_>>()).await;
    let running = world.start_tapped(&endpoint).await;
    let home = &running.home;
    let (one, _one) = device(&running);
    let (two, _two) = device(&running);
    for device in [one, two] {
        home.take(device, ToHome::DesktopControl { take: true });
    }

    let chat = chat_id();
    let mut watcher = Watcher::new(&running, chat);
    world.new_chat(chat, "Open example.com");
    until_streamed(&mut watcher, WAITING).await;
    // The list's result, or error, came while the desktop was held.
    world
        .until("the list's answer", |model| {
            let shown = path(model, &chat);
            shown
                .iter()
                .any(|node| node.contains(" l1: "))
                .then_some(())
        })
        .await;

    home.take(one, ToHome::DesktopControl { take: false });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let answered = |model: &Model| {
        (path(model, &chat).last()? == "assistant: Opened").then_some(())
    };
    assert_eq!(answered(&world.model()), None);
    home.disconnect(two);
    world.until("the answer", answered).await;
    running.stop().await;
}

/// A machine home has no browser, so a device's control of a desktop
/// changes nothing there: its turns run on.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_ignores_a_desktop_control() {
    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Hello")]).await;
    let running = world.start_agent(&endpoint).await;
    let (device, _rx) = device(&running);
    running
        .home
        .take(device, ToHome::DesktopControl { take: true });

    let chat = chat_id();
    world.new_chat(chat, "Hi");
    world
        .until("the answer", |model| {
            (path(model, &chat).last()? == "assistant: Hello").then_some(())
        })
        .await;
    running.stop().await;
}

/// A device in the home's session, and what it is sent.
fn device(
    running: &Running,
) -> (ClientId, mpsc::Receiver<(ClientId, Outbound)>) {
    let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    (running.home.hub.connect(tx), rx)
}

/// Waits until `watcher` has been sent `words` as a line of an item.
async fn until_streamed(watcher: &mut Watcher, words: &str) {
    let line = format!("{words}\n");
    let mut streamed = String::new();
    let wait = async {
        while !streamed.contains(&line) {
            let (_, message) = watcher.0.recv().await.expect("Connected");
            if let Outbound::Session(ToClient::Delta { text, .. }) = message {
                streamed.push_str(&text);
            }
        }
    };
    tokio::time::timeout(PATIENCE, wait)
        .await
        .unwrap_or_else(|_| panic!("Timed out waiting for {words:?}"));
}

/// A page titled "Example".
fn page() -> Site {
    let nodes = vec![node(1, "RootWebArea", "Example", &[])];
    Site {
        title: "Example".to_owned(),
        nodes: Value::Array(nodes),
    }
}
