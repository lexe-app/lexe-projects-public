//! A new account is ready as soon as its recovery code shows, so that what
//! the person asks once the code is saved runs, however long the cloud
//! home's registration takes, and whether or not it fails.

use lexe_bot_core::attach::AttachFlow;

use super::{
    attach::{attach, computer, opening},
    *,
};
use crate::view::AttachState;

/// What is asked while the cloud home's registration waits runs: a link
/// held until the log is followed runs out, and the credit history loads.
#[tokio::test]
async fn runs_what_is_asked_while_the_cloud_home_registers() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    {
        let mut servers = platform.servers();
        servers.hold_home_puts = true;
        servers.hold_log_reads = true;
    }
    sign_up(&client, &mut watch).await;

    let link = computer(&platform, HomeId::from_rng(&mut SysRng::new()));
    client.dispatch(Intent::OpenAttach { link });
    watch.until("opening", opening).await;
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(AttachFlow::LIFE_SECS)).await;
    tokio::time::resume();
    watch
        .until("run out", |w| attach(w) == Some(&AttachState::Expired))
        .await;

    client.dispatch(Intent::OpenCredits);
    watch.until("the credit history", history_read).await;

    platform.servers().hold_home_puts = false;
    servers_hold(&platform, "the cloud home", |s| !s.homes.is_empty()).await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A registration that fails shows why, and leaves the account ready, so
/// what was asked while it waited runs.
#[tokio::test]
async fn a_failed_registration_leaves_the_account_ready() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    {
        let mut servers = platform.servers();
        servers.hold_home_puts = true;
        servers.refuse_on = Some(("/v1/homes/", 409, unknown_refusal()));
    }
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::OpenCredits);

    platform.servers().hold_home_puts = false;
    watch.until("the error", |w| !w.errors.is_empty()).await;
    watch.until("the credit history", history_read).await;
    assert!(watch.ready());
}

/// Whether the credit history's read ended, and found the history.
fn history_read(w: &Watch) -> bool {
    w.credit_history
        .as_ref()
        .is_some_and(|h| !h.loading && h.error.is_none())
}
