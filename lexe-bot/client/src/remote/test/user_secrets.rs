//! The user's secrets on a cloud home: a change goes in the home's session,
//! which it wakes, and shows as the home answers, while the list is the
//! log's. A change of uses carries no value, and goes to a home whose status
//! says it takes one. No view and no `Debug` shows a value.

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

/// Asks `home` to use `name` for `uses` with `sites`, keeping its value.
fn set_uses(
    home: HomeId,
    name: &str,
    uses: &[SecretUseView],
    sites: &str,
) -> Intent {
    Intent::SetSecretUses {
        home: home.to_string(),
        name: name.to_owned(),
        uses: uses.to_vec(),
        sites: sites.to_owned(),
    }
}

/// A ready home's status, running nothing, that says whether it takes
/// `set_secret_uses`.
fn status(sets_secret_uses: bool) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: false,
        checks_writes: false,
        watches_files: false,
        has_trash: false,
        sets_secret_uses,
        stops_through: false,
        sets_effort: false,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito: false,
        no_computer: false,
        privacy_edit: None,
        reaches_outside_tee: false,
        enclaves: None,
    }
}

/// Brings `home`'s `lexebot` up, its status saying whether it takes
/// `set_secret_uses`; returns what its sessions receive, and what they are
/// to send.
#[allow(clippy::type_complexity)]
fn greeting(
    platform: &TestPlatform,
    client: &Client,
    home: HomeId,
    sets_secret_uses: bool,
) -> (Arc<Mutex<Vec<ToHome>>>, Arc<Mutex<Vec<ToClient>>>) {
    lexebot_greets(platform, client, home, vec![status(sets_secret_uses)]);
    let servers = platform.servers();
    let lexebot = &servers.lexebots[&home];
    (lexebot.received.clone(), lexebot.sends.clone())
}

/// The changes of secrets that `received` holds.
fn changes_heard(received: &Mutex<Vec<ToHome>>) -> Vec<ToHome> {
    let received = received.lock().unwrap();
    let changes = received.iter().filter(|message| {
        matches!(
            message,
            ToHome::PutSecret { .. }
                | ToHome::SetSecretUses { .. }
                | ToHome::DeleteSecret { .. }
        )
    });
    changes.cloned().collect()
}

/// Waits until `received` holds `len` changes of secrets; returns them.
async fn changes(received: &Mutex<Vec<ToHome>>, len: usize) -> Vec<ToHome> {
    let heard = async || changes_heard(received).len() >= len;
    poll_until("changes of secrets", heard).await;
    changes_heard(received)
}

/// What this device can check fails at once, by its field, and holds no
/// value. A secret put while its home is asleep wakes it and goes once its
/// session opens, with its sites in lowercase and blank lines left out. An
/// answer to another request changes nothing, and a refusal shows by its
/// field, with no value left to send.
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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
    let why = "Cloud didn't answer. Check the list, and try again.";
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

/// A change of uses goes to the home at once, with its sites as a put's go
/// and no value, and shows the home's answer: done, or refused by its
/// field. A use or a site this device can check fails at once, and sends
/// nothing. One the home never answers fails as a put does.
#[tokio::test(start_paused = true)]
async fn a_change_of_uses_goes_without_a_value() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = greeting(&platform, &client, cloud, true);
    watch
        .until("taking changes of uses", |w| shown(w, cloud).sets_uses)
        .await;
    let both = [SecretUseView::Request, SecretUseView::Page];

    // Refused here: no use, then a site with a port.
    let field = |w: &Watch| match change(w, cloud) {
        Some(SecretChangeState::Failed { field, .. }) => field,
        _ => None,
    };
    client.dispatch(set_uses(cloud, "stripe-key", &[], ""));
    let unused = Some(SecretFieldView::Uses);
    watch.until("no use refused", |w| field(w) == unused).await;
    client.dispatch(set_uses(cloud, "stripe-key", &both, "a.com:443"));
    let ported = Some(SecretFieldView::Sites);
    watch.until("a site refused", |w| field(w) == ported).await;
    let accepted = |w: &Watch| shown(w, cloud).change.map(|c| c.accepted);
    assert_eq!(accepted(&watch), Some(false));

    let sites = "API.Stripe.com\n\n  dashboard.stripe.com \n";
    client.dispatch(set_uses(cloud, "stripe-key", &both, sites));
    let heard = changes(&received, 1).await;
    let [
        ToHome::SetSecretUses {
            request,
            name,
            uses,
            sites,
        },
    ] = heard.as_slice()
    else {
        panic!("One change of uses: {heard:?}");
    };
    assert_eq!(name, "stripe-key");
    assert_eq!(*uses, [SecretUse::Request, SecretUse::Page]);
    assert_eq!(*sites, ["api.stripe.com", "dashboard.stripe.com"]);
    let going = |w: &Watch| {
        let change = shown(w, cloud).change;
        change.is_some_and(|change| change.accepted && !change.deleting)
    };
    watch.until("accepted", going).await;

    // Refused by the home, by its field.
    let why = "No secret is named stripe-key";
    let refused = Refusal::of(SecretField::Name, why);
    sends.lock().unwrap().push(ToClient::SecretChanged {
        request: *request,
        outcome: SecretOutcome::Refused(refused),
    });
    let refused = Some(SecretChangeState::Failed {
        field: Some(SecretFieldView::Name),
        why: why.to_owned(),
    });
    watch
        .until("refused", |w| change(w, cloud) == refused)
        .await;

    // Done, then one never answered.
    let program = [SecretUseView::Program];
    client.dispatch(set_uses(cloud, "deploy-key", &program, "a.com"));
    let heard = changes(&received, 2).await;
    let ToHome::SetSecretUses { request, sites, .. } = &heard[1] else {
        panic!("A change of uses: {heard:?}");
    };
    assert!(sites.is_empty(), "{sites:?}");
    sends.lock().unwrap().push(ToClient::SecretChanged {
        request: *request,
        outcome: SecretOutcome::Done,
    });
    let done = Some(SecretChangeState::Done);
    watch.until("done", |w| change(w, cloud) == done).await;
    client.dispatch(set_uses(cloud, "deploy-key", &program, ""));
    changes(&received, 3).await;
    let why = "Cloud didn't answer. Check the list, and try again.";
    let unanswered = Some(SecretChangeState::Failed {
        field: None,
        why: why.to_owned(),
    });
    watch
        .until("unanswered", |w| change(w, cloud) == unanswered)
        .await;
    assert_eq!(changes_heard(&received).len(), 3);
}

/// A change of uses asleep wakes the home, and goes once its session opens.
/// Whether the home takes one follows its last status, kept while the home
/// sleeps.
#[tokio::test(start_paused = true)]
async fn whether_uses_change_follows_the_status() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (_, sends) = greeting(&platform, &client, cloud, false);
    watch.until("online", online(cloud)).await;
    assert!(!shown(&watch, cloud).sets_uses);
    sends.lock().unwrap().push(status(true));
    watch
        .until("taking changes of uses", |w| shown(w, cloud).sets_uses)
        .await;

    platform.servers().lexebots.remove(&cloud);
    watch
        .until("asleep", state_is(cloud, HomeState::Asleep))
        .await;
    assert!(shown(&watch, cloud).sets_uses);
    let wakes = platform.servers().wakes;
    let program = [SecretUseView::Program];
    client.dispatch(set_uses(cloud, "deploy-key", &program, ""));
    let saving = Some(SecretChangeState::Saving);
    watch.until("saving", |w| change(w, cloud) == saving).await;
    servers_hold(&platform, "the wake", |s| s.wakes > wakes).await;

    let (received, sends) = greeting(&platform, &client, cloud, true);
    let heard = changes(&received, 1).await;
    assert!(
        matches!(heard.as_slice(), [ToHome::SetSecretUses { .. }]),
        "{heard:?}"
    );
    sends.lock().unwrap().push(status(false));
    watch
        .until("no longer", |w| !shown(w, cloud).sets_uses)
        .await;
}

/// A machine home keeps no secrets, so a change of uses of one is refused
/// at once.
#[tokio::test(start_paused = true)]
async fn a_machine_home_takes_no_change_of_uses() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let listed = |w: &Watch| w.homes.iter().any(|h| h.id == laptop.to_string());
    watch.until("the laptop", listed).await;

    let program = [SecretUseView::Program];
    client.dispatch(set_uses(laptop, "deploy-key", &program, ""));
    watch.until("the refusal", |w| !w.errors.is_empty()).await;
    let messages = watch.errors.iter().map(|e| e.message.as_str());
    let messages = messages.collect::<Vec<_>>();
    assert_eq!(messages, ["Only Cloud keeps secrets"]);
    assert!(shown(&watch, laptop).change.is_none());
}
