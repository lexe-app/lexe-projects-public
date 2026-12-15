//! Adding a computer from its link: the device reads what the computer asks
//! only once the account follows the log, and refuses a computer that names
//! a home the account has.

use lexe_bot_core::{
    attach::{AttachFlow, MachineAttach, MachineHello},
    keys::AttachSecret,
};

use super::*;
use crate::view::AttachState;

/// The name each computer asks to be added as.
const NAME: &str = "Studio desktop";

/// How long a test waits for a request that must not come.
const SETTLE: Duration = Duration::from_millis(500);

/// A link opened while the account doesn't follow the log is held: the
/// device asks the mailbox nothing until the account does, then reads what
/// the computer asks.
#[tokio::test]
async fn opens_a_link_once_the_account_follows_the_log() {
    let (client, platform, mut watch) = unlocked_behind().await;
    let link = computer(&platform, HomeId::from_rng(&mut SysRng::new()));
    client.dispatch(Intent::OpenAttach { link });
    watch.until("opening", opening).await;
    tokio::time::sleep(SETTLE).await;
    assert_ne!(watch.sync(), Some(&SyncState::Live));
    assert!(!asked_mailbox(&platform), "Opened before the log was live");

    platform.servers().hold_log_reads = false;
    let asking = AttachState::Asking {
        name: NAME.to_owned(),
    };
    watch
        .until("the computer asks", |w| attach(w) == Some(&asking))
        .await;
}

/// A held link is dropped on lock: the next unlock opens nothing.
#[tokio::test]
async fn drops_a_held_link_on_lock() {
    let (client, platform, mut watch) = unlocked_behind().await;
    let link = computer(&platform, HomeId::from_rng(&mut SysRng::new()));
    client.dispatch(Intent::OpenAttach { link });
    watch.until("opening", opening).await;

    client.dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    platform.servers().hold_log_reads = false;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("live", live).await;
    tokio::time::sleep(SETTLE).await;
    assert!(!asked_mailbox(&platform), "Opened a link dropped on lock");
    assert_eq!(attach(&watch), None);
}

/// A link held for as long as a flow lasts ends as run out.
#[tokio::test]
async fn a_held_link_runs_out() {
    let (client, platform, mut watch) = unlocked_behind().await;
    let link = computer(&platform, HomeId::from_rng(&mut SysRng::new()));
    client.dispatch(Intent::OpenAttach { link });
    watch.until("opening", opening).await;

    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(AttachFlow::LIFE_SECS)).await;
    tokio::time::resume();
    watch
        .until("run out", |w| attach(w) == Some(&AttachState::Expired))
        .await;
    assert!(!asked_mailbox(&platform));
}

/// A computer that names a home of the account, the cloud home or a
/// machine home, retired or not, is refused as a link that isn't valid
/// before it shows. The device writes it no reply, and neither registers
/// nor records it.
#[tokio::test]
async fn refuses_a_computer_naming_a_home_of_the_account() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let retired = machine_home(&platform, &writer, "Old laptop", true);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    // The cloud home and the laptop, but not the retired home.
    let both = |w: &Watch| shows(laptop)(w) && w.homes.len() == 2;
    watch.until("the homes", both).await;
    let cloud = watch.homes.iter().find(|h| h.id != laptop.to_string());
    let cloud = cloud.unwrap().id.parse::<HomeId>().unwrap();

    for home in [cloud, retired, laptop] {
        let asked = platform.servers().urls.len();
        client.dispatch(Intent::OpenAttach {
            link: computer(&platform, home),
        });
        watch
            .until("the link read", |w| attach(w).is_some() && !opening(w))
            .await;
        assert_eq!(attach(&watch), Some(&AttachState::Expired), "{home}");
        let urls = platform.servers().urls[asked..].to_vec();
        let read = urls.iter().any(|url| url.contains("/v1/attach/1?"));
        assert!(read, "{urls:?}");
        let wrote = |url: &String| {
            url.contains("/v1/attach/2")
                || url.ends_with(&format!("/v1/homes/{home}"))
                || url.ends_with("/v1/log/append")
        };
        assert!(!urls.iter().any(wrote), "{urls:?}");

        client.dispatch(Intent::CancelAttach);
        watch.until("cancelled", |w| attach(w).is_none()).await;
    }
    assert_eq!(platform.servers().homes[&laptop].name, "Laptop");
}

/// A computer that names a home the backend has, but this device's view of
/// the log doesn't show, gets as far as the backend, which refuses to add
/// it. So it ends as a link that isn't valid, and the device writes no
/// record. The home keeps its name.
#[tokio::test]
async fn ends_as_not_valid_when_the_backend_has_the_home() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    watch.until("live", live).await;
    // The cloud home's record, which the account appends after sign-up.
    let appended = |s: &Servers| s.urls.iter().any(|u| u.ends_with("/append"));
    servers_hold(&platform, "the cloud home's record", appended).await;

    let laptop = HomeId::from_rng(&mut SysRng::new());
    let put = PutHomeRequest {
        kind: HomeKind::Machine,
        name: "Laptop".to_owned(),
        new: false,
        pk: None,
    };
    platform.servers().homes.insert(laptop, put);
    client.dispatch(Intent::OpenAttach {
        link: computer(&platform, laptop),
    });
    let asking = AttachState::Asking {
        name: NAME.to_owned(),
    };
    watch
        .until("the computer asks", |w| attach(w) == Some(&asking))
        .await;

    let asked = platform.servers().urls.len();
    client.dispatch(Intent::ApproveAttach);
    watch
        .until("not valid", |w| attach(w) == Some(&AttachState::Expired))
        .await;
    tokio::time::sleep(SETTLE).await;
    let urls = platform.servers().urls[asked..].to_vec();
    let put = format!("/v1/homes/{laptop}");
    assert!(urls.iter().any(|url| url.ends_with(&put)), "{urls:?}");
    let appended = urls.iter().any(|url| url.ends_with("/v1/log/append"));
    assert!(!appended, "{urls:?}");
    assert!(!shows(laptop)(&watch));
    assert_eq!(platform.servers().homes[&laptop].name, "Laptop");
}

/// Signs up, then locks and unlocks while the log's reads wait, so the
/// account is unlocked but doesn't follow the log until they are let
/// through.
async fn unlocked_behind() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    watch.until("live", live).await;
    client.dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    platform.servers().hold_log_reads = true;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", Watch::ready).await;
    (client, platform, watch)
}

/// The link of a computer that asks to be added as `home`, whose first
/// message the mailbox holds, and which answers a reply with yes.
pub(super) fn computer(platform: &TestPlatform, home: HomeId) -> Secret {
    let rng = &mut SysRng::new();
    let secret = AttachSecret::from_rng(rng);
    let hello = MachineHello {
        home,
        home_pk: *HomeKey::from_rng(rng).public_key(),
        keys: false,
        name: NAME.to_owned(),
    };
    let (machine, message) =
        MachineAttach::start(rng, &secret, &hello).unwrap();
    let flow = lexe_hex::hex::encode(secret.derive_flow_id().as_bytes());
    let mut servers = platform.servers();
    servers.hellos.insert(flow.clone(), message);
    servers.machines.insert(flow, machine);
    Secret::new(secret.link("http://web.test").expose_secret().clone())
}

/// Whether the client asked the attach mailbox anything.
fn asked_mailbox(platform: &TestPlatform) -> bool {
    let servers = platform.servers();
    servers.urls.iter().any(|url| url.contains("/v1/attach/"))
}

/// The computer being added, as the account shows it.
pub(super) fn attach(w: &Watch) -> Option<&AttachState> {
    match &w.session {
        Some(SessionView::Ready { account }) => account.attach.as_ref(),
        _ => None,
    }
}

pub(super) fn opening(w: &Watch) -> bool {
    attach(w) == Some(&AttachState::Opening)
}

fn live(w: &Watch) -> bool {
    w.sync() == Some(&SyncState::Live)
}

fn locked(w: &Watch) -> bool {
    matches!(w.session, Some(SessionView::Locked { .. }))
}
