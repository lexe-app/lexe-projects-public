//! A connector's flow over a home's session: what a pasted token reaches,
//! and a flow its home says nothing of.

use lexe_bot_core::ids::ConnectorId;

use super::*;
use crate::view::ConnectTarget;

/// A token pasted for a connector goes to its home in each start of its
/// flow, and nowhere else: no view, error or stored value holds it. A flow
/// whose home says no word of it within its time fails.
#[tokio::test]
async fn pastes_a_connectors_token_and_keeps_it_nowhere() {
    const TOKEN: &str = "5f0d1c4e2a9b8c7d6e5f4a3b2c1d0e9f";
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let mut updates = client.subscribe();
    let paste = Intent::ConnectConnector {
        home: cloud.to_string(),
        target: ConnectTarget::Address {
            url: "https://tasks.example/mcp".to_owned(),
            name: None,
        },
        token: Some(Secret::new(TOKEN)),
    };
    assert!(!format!("{paste:?}").contains(TOKEN));
    let flow = |w: &Watch| {
        let flow = home_connect(w, cloud)?.flow.as_ref()?;
        Some(flow.state.clone())
    };
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    // The home says nothing of the first.
    client.dispatch(paste.clone());
    let unheard = "Couldn't reach Cloud. Try again.";
    watch
        .until("unheard", |w| match flow(w) {
            Some(ConnectState::Failed { error }) => error.message == unheard,
            _ => false,
        })
        .await;

    client.dispatch(paste);
    let starts = || {
        let received = received.lock().unwrap();
        let starts = received.iter().filter_map(|message| match message {
            ToHome::ConnectConnector { flow, token, .. } =>
                Some((*flow, token.as_ref()?.expose().to_owned())),
            _ => None,
        });
        starts.collect::<Vec<_>>()
    };
    poll_until("the second start", async || starts().len() >= 2).await;
    let sent = starts();
    assert!(sent.iter().all(|(_, token)| token == TOKEN), "{sent:?}");
    let connected = ConnectOutcome::ConnectorConnected {
        connector: ConnectorId::from_array([1; 16]),
    };
    sends.lock().unwrap().push(ToClient::ConnectEnded {
        flow: sent[1].0,
        outcome: connected,
    });
    let done = Some(ConnectState::Connected);
    watch.until("connected", |w| flow(w) == done).await;

    // Every view and error sent, and every value stored.
    let mut shown = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        shown.push(serde_json::to_string(&update).unwrap());
    }
    assert!(shown.len() > 2);
    assert!(shown.iter().all(|update| !update.contains(TOKEN)));
    let written = platform.written.lock().unwrap();
    assert!(written.iter().all(|value| !holds(value, TOKEN)));
}
