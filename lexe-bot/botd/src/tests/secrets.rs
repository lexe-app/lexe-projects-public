//! Nothing a home holds in confidence leaves it.

use lexe_bot_core::log::{Body, HomeKind};
use lexe_hex::hex;
use secrecy::ExposeSecret;

use super::*;

/// No node, delta or record carries a secret of the home's, whether a
/// tool's output, a call's arguments or a streamed reply holds it, even
/// split across two pieces, on either kind of home.
#[tokio::test(flavor = "multi_thread")]
async fn no_node_carries_a_secret() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let a = hex::encode(world.account.agent_secret().expose_secret());
        let home_key = world.account.home_key(&world.home, kind);
        let home_key = hex::encode(home_key.expose_secret());

        // The computer prints the home key; the model writes A, in a call
        // and in a reply whose pieces split it.
        let printed = home_key.clone();
        world.computer.on_exec(move |_| ExecOutput {
            stdout: format!("key: {printed}\n").into_bytes(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        });
        let (head, tail) = a.split_at(a.len() / 2);
        let reply = Step::Item {
            deltas: vec![
                (DeltaField::Text, format!("A is {head}")),
                (DeltaField::Text, format!("{tail}, done")),
            ],
            payload: Payload::Assistant {
                text: format!("A is {a}, done"),
                reasoning: None,
                model: ModelId::from("glm-5.3"),
                usage: None,
            },
        };
        let script = vec![exec("c1", &format!("echo {a}")), reply];
        let (running, _) = world.start(vec![script]).await;
        let c = chat_id();
        let mut watcher = Watcher::new(&running, c);
        let new = world.new_chat(c, "hi");
        world.answered(new).await;
        let expected = [
            "user: hi".to_owned(),
            "call c1".to_owned(),
            "result c1: key: [secret]\n".to_owned(),
            "assistant: A is [secret], done".to_owned(),
        ];
        world
            .path_is(c, &expected.each_ref().map(String::as_str))
            .await;

        let records = test_utils::records(&world.backend, &world.account);
        let call = records.iter().find_map(|record| match &record.body {
            Body::Node(node) => match &node.payload {
                Payload::ToolCall { input, .. } => Some(input.clone()),
                _ => None,
            },
            _ => None,
        });
        assert!(call.unwrap().contains("[secret]"));
        let streamed = watcher.streamed();
        assert!(streamed.contains("A is [secret], done"), "{streamed}");
        let everything = format!("{records:?}{streamed}");
        for secret in [&a, &home_key] {
            assert!(!everything.contains(secret.as_str()), "{kind:?}");
        }
        running.stop().await;
    }
}
