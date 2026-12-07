//! The user's secrets on a cloud home: a change goes in the home's session,
//! which it wakes, and shows as the home answers, while the list is the
//! log's. No view and no `Debug` shows a value.

use lexe_bot_core::{
    log::{SecretUse, UserSecret},
    secret::{Refusal, SecretField},
    session::SecretOutcome,
};

use super::*;
use crate::secrets::{
    HomeSecretsView, SecretChangeState, SecretFieldView, SecretUseView,
    SecretView,
};

/// A secret's value.
const VALUE: &str = "sk_test_4eC39HqLyjWDarjtT1zdp7dc";

/// What `home`'s secrets show.
fn shown(w: &Watch, home: HomeId) -> HomeSecretsView {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    shown.map(|home| home.secrets.clone()).unwrap_or_default()
}

/// Where the change that `home` shows is.
fn change(w: &Watch, home: HomeId) -> Option<SecretChangeState> {
    shown(w, home).change.map(|change| change.state)
}

/// Asks `home` to keep `name`, of [`VALUE`], for `uses` with `sites`.
fn put(
    home: HomeId,
    name: &str,
    uses: &[SecretUseView],
    sites: &str,
) -> Intent {
    Intent::PutSecret {
        home: home.to_string(),
        name: name.to_owned(),
        value: Secret::new(VALUE),
        uses: uses.to_vec(),
        sites: sites.to_owned(),
    }
}

/// Waits until `received` holds `len` changes of secrets; returns them.
async fn changes(received: &Mutex<Vec<ToHome>>, len: usize) -> Vec<ToHome> {
    let changes = || {
        let received = received.lock().unwrap();
        let changes = received.iter().filter(|message| {
            matches!(
                message,
                ToHome::PutSecret { .. } | ToHome::DeleteSecret { .. }
            )
        });
        changes.cloned().collect::<Vec<_>>()
    };
    poll_until("changes of secrets", async || changes().len() >= len).await;
    changes()
}

/// What this device can check fails at once, by its field, and holds no
/// value. A secret put while its home is asleep wakes it and goes once its
/// session opens, with its sites in lowercase and blank lines left out. An
/// answer to another request changes nothing, and a refusal shows by its
/// field, with no value left to send.
#[tokio::test]
async fn a_put_wakes_the_home_and_goes_once_open() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let both = [SecretUseView::Request, SecretUseView::Program];

    client.dispatch(put(cloud, "Stripe Key", &both, "api.stripe.com"));
    let name_refused = |w: &Watch| {
        matches!(
            change(w, cloud),
            Some(SecretChangeState::Failed {
                field: Some(SecretFieldView::Name),
                ..
            })
        )
    };
    watch.until("the name refused", name_refused).await;
    let accepted = |w: &Watch| shown(w, cloud).change.map(|c| c.accepted);
    assert_eq!(accepted(&watch), Some(false));
    let unsent = || {
        client
            .inner()
            .update_account(|a| a.state.secret_to_send(cloud))
    };
    assert_eq!(unsent(), Some(None));

    let wakes = platform.servers().wakes;
    let sites = "API.Stripe.com\n\n  files.stripe.com \n";
    client.dispatch(put(cloud, "stripe-key", &both, sites));
    let saving = Some(SecretChangeState::Saving);
    watch.until("saving", |w| change(w, cloud) == saving).await;
    assert_eq!(accepted(&watch), Some(true));
    servers_hold(&platform, "the wake", |s| s.wakes > wakes).await;

    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let heard = changes(&received, 1).await;
    let [
        ToHome::PutSecret {
            request,
            name,
            value,
            uses,
            sites,
        },
    ] = heard.as_slice()
    else {
        panic!("One put: {heard:?}");
    };
    assert_eq!((name.as_str(), value.expose()), ("stripe-key", VALUE));
    assert_eq!(*uses, [SecretUse::Request, SecretUse::Program]);
    assert_eq!(*sites, ["api.stripe.com", "files.stripe.com"]);
    let shown = format!("{heard:?} {:?}", watch.homes);
    assert!(!shown.contains(VALUE), "{shown}");

    let why = "files.stripe.com isn't on the public internet";
    let refused = Refusal::of(SecretField::Sites, why);
    sends.lock().unwrap().extend([
        ToClient::SecretChanged {
            request: request + 1,
            outcome: SecretOutcome::Done,
        },
        ToClient::SecretChanged {
            request: *request,
            outcome: SecretOutcome::Refused(refused),
        },
    ]);
    let refused = Some(SecretChangeState::Failed {
        field: Some(SecretFieldView::Sites),
        why: why.to_owned(),
    });
    watch
        .until("refused", |w| change(w, cloud) == refused)
        .await;
    assert_eq!(accepted(&watch), Some(true));
    assert_eq!(unsent(), Some(None));
}

/// A change asked of a home whose session is open goes at once and shows
/// done when the home says so, and the list is what the log records. A
/// program's secret goes with no sites. A delete that the home never
/// answers fails, as from a home too old to know secrets; dismissed, it
/// shows no more.
#[tokio::test]
async fn a_change_shows_its_answer_or_fails_unanswered() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let home = cloud.to_string();
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    let program = [SecretUseView::Program];
    client.dispatch(put(cloud, "deploy-key", &program, "api.stripe.com"));
    let heard = changes(&received, 1).await;
    let [ToHome::PutSecret { request, sites, .. }] = heard.as_slice() else {
        panic!("One put: {heard:?}");
    };
    assert!(sites.is_empty(), "{sites:?}");
    let secret = UserSecret {
        home: cloud,
        name: "deploy-key".to_owned(),
        uses: vec![SecretUse::Program],
        sites: Vec::new(),
    };
    let writer = Writer::of(&client);
    writer.write(&mut platform.servers(), cloud.into(), Body::Secret(secret));
    let done = ToClient::SecretChanged {
        request: *request,
        outcome: SecretOutcome::Done,
    };
    sends.lock().unwrap().push(done);
    let done = Some(SecretChangeState::Done);
    watch.until("done", |w| change(w, cloud) == done).await;
    let listed = [SecretView {
        name: "deploy-key".to_owned(),
        uses: vec![SecretUseView::Program],
        sites: Vec::new(),
    }];
    watch
        .until("listed", |w| shown(w, cloud).kept == listed)
        .await;

    let name = "deploy-key".to_owned();
    client.dispatch(Intent::DeleteSecret {
        home: home.clone(),
        name: name.clone(),
    });
    let heard = changes(&received, 2).await;
    let ToHome::DeleteSecret { name: deleted, .. } = &heard[1] else {
        panic!("A delete: {heard:?}");
    };
    assert_eq!(*deleted, name);
    let why = "The home didn't answer. Check the list, and try again.";
    let unanswered = Some(SecretChangeState::Failed {
        field: None,
        why: why.to_owned(),
    });
    watch
        .until("unanswered", |w| change(w, cloud) == unanswered)
        .await;
    client.dispatch(Intent::DismissSecretChange { home });
    watch
        .until("dismissed", |w| shown(w, cloud).change.is_none())
        .await;
}
