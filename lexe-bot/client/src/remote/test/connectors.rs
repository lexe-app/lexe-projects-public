//! A connector's flow over a home's session: what a pasted token reaches,
//! and a flow its home says nothing of.

use lexe_bot_core::ids::ConnectorId;

use super::*;
use crate::{
    connections::START_WAIT, remote::sessions::FLOWS_KEPT, view::ConnectTarget,
};

/// A token pasted for a connector goes to its home in each start of its
/// flow, and nowhere else: no view, error, stored value or session holds
/// it. A flow pasted while its home is out of reach starts as the home's
/// session opens, and Cancel cancels it. A flow whose home says no word of
/// it within its time fails and is cancelled there, and still shows a
/// connect that the home made before the cancel.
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

    // The first starts as the session opens.
    client.dispatch(paste.clone());
    let starting = Some(ConnectState::Starting);
    watch.until("starting", |w| flow(w) == starting).await;
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let starts = || {
        let received = received.lock().unwrap();
        let starts = received.iter().filter_map(|message| match message {
            ToHome::ConnectConnector { flow, token, .. } =>
                Some((*flow, token.as_ref()?.expose().to_owned())),
            _ => None,
        });
        starts.collect::<Vec<_>>()
    };
    poll_until("the first start", async || !starts().is_empty()).await;
    client.dispatch(Intent::DismissConnection {
        home: cloud.to_string(),
    });
    let cancel = ToHome::ConnectCancel {
        flow: starts()[0].0,
    };
    let cancelled = async || received.lock().unwrap().contains(&cancel);
    poll_until("its cancel", cancelled).await;
    watch.until("dismissed", |w| flow(w).is_none()).await;

    // The home says nothing of the second.
    tokio::time::pause();
    let sent_at = tokio::time::Instant::now();
    client.dispatch(paste);
    let unheard = "Couldn't reach Cloud. Try again.";
    watch
        .until("unheard", |w| match flow(w) {
            Some(ConnectState::Failed { error }) => error.message == unheard,
            _ => false,
        })
        .await;
    assert!(sent_at.elapsed() >= START_WAIT);
    let sent = starts();
    assert!(sent.iter().all(|(_, token)| token == TOKEN), "{sent:?}");
    let &[_, (second, _)] = &sent[..] else {
        panic!("Two starts: {sent:?}");
    };
    let cancel = ToHome::ConnectCancel { flow: second };
    let cancelled = async || received.lock().unwrap().contains(&cancel);
    poll_until("its cancel at the deadline", cancelled).await;

    let connected = ConnectOutcome::ConnectorConnected {
        connector: ConnectorId::from_array([1; 16]),
    };
    sends.lock().unwrap().push(ToClient::ConnectEnded {
        flow: second,
        outcome: connected,
    });
    let done = Some(ConnectState::Connected);
    watch.until("connected late", |w| flow(w) == done).await;
    tokio::time::resume();

    // Every view and error sent, every value stored, and what each session
    // kept of its flow.
    let mut shown = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        shown.push(serde_json::to_string(&update).unwrap());
    }
    assert!(shown.len() > 2);
    assert!(shown.iter().all(|update| !update.contains(TOKEN)));
    let written = platform.written.lock().unwrap();
    assert!(written.iter().all(|value| !holds(value, TOKEN)));
    let kept = FLOWS_KEPT.take();
    assert!(!kept.is_empty());
    assert!(kept.iter().all(|kept| !kept.contains(TOKEN)), "{kept:?}");
}
