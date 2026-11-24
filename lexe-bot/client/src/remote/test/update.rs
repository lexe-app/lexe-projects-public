//! A machine home's newer release of `lexebot`, which shows while the home's
//! session is open and its status names it.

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
    }
}

/// What `home` shows of its update.
fn update(w: &Watch, home: HomeId) -> Option<HomeUpdate> {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    shown?.update.clone()
}

/// A machine home's update shows while its status names one, and goes with
/// a status that names none, or as its session closes: what a closed
/// session last said is not shown.
#[tokio::test]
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
