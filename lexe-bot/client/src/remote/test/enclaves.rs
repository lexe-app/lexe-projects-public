//! The cloud home's report of its checkers shows in Settings, and is kept
//! as the checks of the hosts are. A computer's shows not at all.

use lexe_bot_core::{
    enclave::{EnclaveCheck, Enclaves},
    session::{DiskUse, SandboxState},
};

use super::*;
use crate::{
    verification::{
        EnclaveCheckView, EnclaveChecks, EnclavesView, router_report,
    },
    view::{HomeView, SandboxView},
};

/// A ready home's status, running nothing, that reports `enclaves` and
/// says `disk` and `sandbox`.
fn status(
    enclaves: Option<Enclaves>,
    disk: Option<DiskUse>,
    sandbox: Option<SandboxState>,
) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox,
        lexebot: None,
        update: None,
        halted: None,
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
        enclaves,
    }
}

/// That the models' checker verified Tinfoil's router enclave, and that
/// web search's failed.
fn verified() -> Enclaves {
    Enclaves {
        models: EnclaveCheck::Verified(Box::new(router_report(1_000))),
        search: Some(EnclaveCheck::Failed),
    }
}

/// The report Settings show.
fn reported(w: &Watch) -> Option<EnclavesView> {
    w.settings.as_ref()?.verification.enclaves.clone()
}

fn home(w: &Watch, home: HomeId) -> Option<&HomeView> {
    w.homes.iter().find(|h| h.id == home.to_string())
}

/// What the device keeps of the report.
async fn kept(platform: &TestPlatform) -> Option<Vec<u8>> {
    let key = EnclaveChecks::KEY.to_owned();
    platform.native.load(key).await.unwrap()
}

/// A cloud home's report shows, and a status without one, as an older
/// home's, changes nothing. A restart reads it back, unless it is mangled
/// or too large, and a sign-out deletes it.
#[tokio::test(start_paused = true)]
async fn keeps_the_cloud_homes_report() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (_, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    watch.until("the settings", |w| w.settings.is_some()).await;
    assert_eq!(reported(&watch), None);

    sends
        .lock()
        .unwrap()
        .push(status(Some(verified()), None, None));
    watch.until("the report", |w| reported(w).is_some()).await;
    let shown = reported(&watch).unwrap();
    let EnclaveCheckView::Verified { report } = &shown.models else {
        panic!("not verified: {:?}", shown.models);
    };
    assert_eq!(report.host, "router-0.tinfoil.sh");
    assert_eq!(shown.search, Some(EnclaveCheckView::Failed));

    let disk = DiskUse {
        total_bytes: 30 << 30,
        used_bytes: 10 << 30,
    };
    sends.lock().unwrap().push(status(None, Some(disk), None));
    let disk_shown =
        |w: &Watch| home(w, cloud).is_some_and(|h| h.disk.is_some());
    watch.until("the disk", disk_shown).await;
    assert_eq!(reported(&watch), Some(shown.clone()));
    poll_until("the report kept", async || kept(&platform).await.is_some())
        .await;

    // A restart reads the report back, which no status made anew.
    let restart = async |client: Client, watch: Watch| {
        drop(watch);
        drop(client);
        let client = Client::new(config(), platform.clone()).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("ready again", Watch::ready).await;
        watch.until("the settings", |w| w.settings.is_some()).await;
        (client, watch)
    };
    let (client, watch) = restart(client, watch).await;
    assert_eq!(reported(&watch), Some(shown));

    // A mangled one reads as none, as does one too large.
    let key = EnclaveChecks::KEY.to_owned();
    let mut json = kept(&platform).await.unwrap();
    let mangled = String::from_utf8(json.clone()).unwrap();
    let mangled = mangled.replace("router-0.tinfoil.sh", "router-0 tinfoil");
    platform
        .store(key.clone(), Some(mangled.into()))
        .await
        .unwrap();
    let (client, watch) = restart(client, watch).await;
    assert_eq!(reported(&watch), None);
    json.resize(20_000, b' ');
    platform.store(key, Some(json)).await.unwrap();
    let (client, mut watch) = restart(client, watch).await;
    assert_eq!(reported(&watch), None);

    // A sign-out deletes what the device kept of it.
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(w.session, Some(SessionView::SignedOut { .. }))
        })
        .await;
    assert_eq!(kept(&platform).await, None);
}

/// A computer's report doesn't show, as nothing on the page vouches for a
/// computer, and isn't kept.
#[tokio::test(start_paused = true)]
async fn keeps_no_report_of_a_computer() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let (_, sends) = lexebot_heard(&platform, &client, laptop);
    watch.until("online", online(laptop)).await;
    let in_force = Some(SandboxState::InForce);
    sends
        .lock()
        .unwrap()
        .push(status(Some(verified()), None, in_force));
    let sandboxed = |w: &Watch| {
        home(w, laptop).is_some_and(|h| h.sandbox == Some(SandboxView::InForce))
    };
    watch.until("the sandbox", sandboxed).await;
    assert_eq!(reported(&watch), None);
    assert_eq!(kept(&platform).await, None);
}
