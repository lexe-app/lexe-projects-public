//! A cloud home's disk shows as its status last said, through sleep, until
//! the home starts over. A machine home's shows not at all.

use lexe_bot_core::session::{DiskUse, SandboxState};

use super::*;
use crate::view::{DiskView, HomeView, SandboxView};

/// A third of a 30 GiB disk used.
const THIRD: DiskUse = DiskUse {
    total_bytes: 30 << 30,
    used_bytes: 10 << 30,
};

/// A ready home's status, running nothing, that says `disk`, and why it
/// halted, if it did.
fn status(disk: Option<DiskUse>, halted: Option<&str>) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: halted.map(str::to_owned),
        disk,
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

/// How `home` shows.
fn home(w: &Watch, home: HomeId) -> Option<&HomeView> {
    w.homes.iter().find(|h| h.id == home.to_string())
}

fn disk(w: &Watch, of: HomeId) -> Option<DiskView> {
    home(w, of)?.disk.clone()
}

/// A status's measure shows, and stays as the home sleeps and wakes, with
/// no measure yet, halted. Started over, the home shows none.
#[tokio::test(start_paused = true)]
async fn keeps_a_disk_through_sleep_until_a_start_over() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (_, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    assert_eq!(disk(&watch, cloud), None);
    sends.lock().unwrap().push(status(Some(THIRD), None));
    let shown = Some(DiskView::new(THIRD));
    watch.until("the disk", |w| disk(w, cloud) == shown).await;

    platform.servers().lexebots.remove(&cloud);
    watch
        .until("asleep", state_is(cloud, HomeState::Asleep))
        .await;
    assert_eq!(disk(&watch, cloud), shown);
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    sends
        .lock()
        .unwrap()
        .push(status(None, Some("The log changed")));
    let halted = |w: &Watch| {
        home(w, cloud)
            .is_some_and(|h| matches!(h.state, HomeState::Halted { .. }))
    };
    watch.until("halted", halted).await;
    assert_eq!(disk(&watch, cloud), shown);

    client.dispatch(Intent::StartOver {
        home: cloud.to_string(),
    });
    let sent = || received.lock().unwrap().contains(&ToHome::StartOver);
    poll_until("start over sent", async || sent()).await;
    platform.servers().lexebots.remove(&cloud);
    watch.until("no disk", |w| disk(w, cloud).is_none()).await;
}

/// A machine home's disk is its user's own, so it shows none, even from a
/// status that says one.
#[tokio::test(start_paused = true)]
async fn shows_no_disk_for_a_machine_home() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (_, sends) = lexebot_heard(&platform, &client, laptop);
    watch.until("online", online(laptop)).await;
    sends.lock().unwrap().push(ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: Some(SandboxState::InForce),
        lexebot: None,
        update: None,
        halted: None,
        disk: Some(THIRD),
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
    });
    let sandboxed = |w: &Watch| {
        home(w, laptop).is_some_and(|h| h.sandbox == Some(SandboxView::InForce))
    };
    watch.until("the sandbox", sandboxed).await;
    assert_eq!(disk(&watch, laptop), None);
}
