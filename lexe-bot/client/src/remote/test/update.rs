//! A machine home's newer release of `lexebot`, which shows while the home's
//! session is open and its status names it, and restarting into it.

use lexe_bot_core::{
    release::{Commit, Release},
    session::SandboxState,
};

use super::*;
use crate::view::HomeUpdate;

/// The release the home has ready.
fn release() -> Release {
    Release {
        version: "0.2.0".parse().unwrap(),
        commit: Commit::from_array([0xab; 20]),
        built: 1_795_000_000,
    }
}

/// How the home shows [`release`].
fn ready() -> Option<HomeUpdate> {
    Some(HomeUpdate {
        release: "0.2.0-abababababab".to_owned(),
        restarting: false,
    })
}

/// How it shows [`release`] once asked to restart into it.
fn restarting() -> Option<HomeUpdate> {
    let ready = ready().unwrap();
    Some(HomeUpdate {
        restarting: true,
        ..ready
    })
}

/// A ready machine home's status, running nothing, that names `update`, or
/// none.
fn status(update: Option<Release>) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: Some(SandboxState::InForce),
        lexebot: None,
        update,
        halted: None,
        disk: None,
        changes_files: false,
        checks_writes: false,
        watches_files: false,
        has_trash: false,
        sets_secret_uses: false,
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

/// What `home` shows of its update.
fn update(w: &Watch, home: HomeId) -> Option<HomeUpdate> {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    shown?.update.clone()
}

/// Asks `home` to restart into its update.
fn update_lexebot(home: HomeId) -> Intent {
    Intent::UpdateLexebot {
        home: home.to_string(),
    }
}

/// How many `update`s `received` holds.
fn updates_sent(received: &Mutex<Vec<ToHome>>) -> usize {
    let received = received.lock().unwrap();
    received.iter().filter(|m| **m == ToHome::Update).count()
}

/// A machine home's update shows while its status names one, and goes with
/// a status that names none, or as its session closes: what a closed
/// session last said is not shown.
#[tokio::test(start_paused = true)]
async fn shows_an_update_while_the_session_is_open() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (_, sends) = lexebot_heard(&platform, &client, laptop);
    watch.until("online", online(laptop)).await;
    assert_eq!(update(&watch, laptop), None);

    sends.lock().unwrap().push(status(Some(release())));
    watch
        .until("the update", |w| update(w, laptop) == ready())
        .await;
    sends.lock().unwrap().push(status(None));
    watch
        .until("no update", |w| update(w, laptop).is_none())
        .await;

    sends.lock().unwrap().push(status(Some(release())));
    watch
        .until("the update again", |w| update(w, laptop) == ready())
        .await;
    platform.servers().lexebots.remove(&laptop);
    let online = online(laptop);
    watch.until("closed", |w| !online(w)).await;
    assert_eq!(update(&watch, laptop), None);
}

/// `update_lexebot` sends `update` on the open session, once however often
/// it is asked, and shows the home restarting, through a status the home
/// sends as it stops, until its session closes, which takes the update with
/// it. Up again on the new release, the home shows none.
#[tokio::test(start_paused = true)]
async fn restarts_a_home_into_its_update() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (received, sends) = lexebot_heard(&platform, &client, laptop);
    sends.lock().unwrap().push(status(Some(release())));
    watch
        .until("the update", |w| update(w, laptop) == ready())
        .await;

    client.dispatch(update_lexebot(laptop));
    client.dispatch(update_lexebot(laptop));
    watch
        .until("restarting", |w| update(w, laptop) == restarting())
        .await;
    poll_until("sent", async || updates_sent(&received) > 0).await;
    sends.lock().unwrap().push(status(Some(release())));
    let left = Cell::new(false);
    let stopping = watch.until("never", |w| {
        left.set(left.get() || update(w, laptop) != restarting());
        false
    });
    let _ = tokio::time::timeout(Duration::from_millis(300), stopping).await;
    assert!(sends.lock().unwrap().is_empty());
    assert!(!left.get(), "{:?}", update(&watch, laptop));
    assert_eq!(updates_sent(&received), 1);

    platform.servers().lexebots.remove(&laptop);
    let online = online(laptop);
    watch.until("closed", |w| !online(w)).await;
    assert_eq!(update(&watch, laptop), None);
    lexebot_up(&platform, &client, laptop);
    watch.until("online again", &online).await;
    assert_eq!(update(&watch, laptop), None);
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A home that fails to switch refuses `update_lexebot`, which ends the
/// restart and tells the user why, in the home's words. The update stays
/// until a status names none, as once its release is gone.
#[tokio::test(start_paused = true)]
async fn shows_a_refused_update() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (received, sends) = lexebot_heard(&platform, &client, laptop);
    sends.lock().unwrap().push(status(Some(release())));
    watch
        .until("the update", |w| update(w, laptop) == ready())
        .await;
    client.dispatch(update_lexebot(laptop));
    watch
        .until("restarting", |w| update(w, laptop) == restarting())
        .await;
    poll_until("sent", async || updates_sent(&received) > 0).await;

    let why = "Failed to switch to lexebot 0.2.0-abababababab: Another update \
               of lexebot runs";
    sends.lock().unwrap().push(ToClient::UpdateRefused {
        why: why.to_owned(),
    });
    watch
        .until("refused", |w| {
            !w.errors.is_empty() && update(w, laptop) == ready()
        })
        .await;
    assert_eq!(watch.errors, [ErrorView::new(ErrorKind::Other, why)]);
    sends.lock().unwrap().push(status(None));
    watch.until("gone", |w| update(w, laptop).is_none()).await;
}

/// `update_lexebot` on a home that shows no update is refused at once, and
/// sends nothing.
#[tokio::test(start_paused = true)]
async fn refuses_an_update_when_none_is_ready() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (received, _) = lexebot_heard(&platform, &client, laptop);
    watch.until("online", online(laptop)).await;

    client.dispatch(update_lexebot(laptop));
    watch.until("refused", |w| !w.errors.is_empty()).await;
    let none = ErrorView::new(ErrorKind::Other, "No update is ready");
    assert_eq!(watch.errors, [none]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(updates_sent(&received), 0);
}
