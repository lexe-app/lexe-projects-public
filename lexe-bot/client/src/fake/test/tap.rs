//! The tap that the demo's recorder reads.

use super::*;
use crate::{client::Tapped, tape::Role};

/// A turn in a new chat taps the chat's records as the log has them, from
/// the device's request to the home's ack, and the home's messages of the
/// run and the reply between.
#[tokio::test(start_paused = true)]
async fn taps_a_turn() {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let mut taps = client.tap().expect("Signed in");
    // The new chat is open, so its home streams the reply's pieces, and a
    // quick question gets a reply that ends the turn.
    client.dispatch(Intent::Focus { chat: None });
    client.dispatch(Intent::Send {
        chat: None,
        text: "A quick one: will it rain tomorrow?".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });

    // What the tap streams up to the ack, which ends the turn.
    let mut records = Vec::new();
    let mut messages = Vec::new();
    loop {
        let next = timeout(Duration::from_secs(600), taps.next()).await;
        match next.expect("The ack").expect("The client lives") {
            Tapped::Record { chat, record } => {
                let acked = matches!(record.body, Body::Ack { .. });
                records.push((chat, record));
                if acked {
                    break;
                }
            }
            Tapped::Message(message) => messages.push(message),
        }
    }

    let (chat, request) = records.first().expect("The request");
    let chat = chat.expect("The new chat");
    assert!(matches!(request.body, Body::Request { .. }));
    assert_eq!(request.role, Role::Device);
    assert_eq!(records.last().unwrap().1.role, Role::Home);
    assert!(records.iter().all(|(of, _)| *of == Some(chat)));
    let has =
        |kind: fn(&Body) -> bool| records.iter().any(|(_, r)| kind(&r.body));
    assert!(has(|body| matches!(body, Body::Chat { .. })));
    assert!(has(|body| matches!(body, Body::Node(_))));

    let thinking = Run {
        chat,
        state: RunState::Thinking,
        error: None,
    };
    assert!(messages.contains(&ToClient::Run(thinking)));
    let replied = messages.iter().any(|message| match message {
        ToClient::Delta { chat: of, .. } => *of == chat,
        _ => false,
    });
    assert!(replied);
}
