//! A new account is ready as soon as its recovery code shows, so that what
//! the person asks once the code is saved runs, however long the cloud
//! home's registration takes, and whether or not it fails. Its tasks then
//! start together, and share one token.

use lexe_bot_core::attach::AttachFlow;

use super::{
    attach::{attach, computer, opening},
    *,
};
use crate::view::AttachState;

/// What is asked while the cloud home's registration waits runs: a link
/// held until the log is followed runs out, and the credit history loads.
#[tokio::test(start_paused = true)]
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
    tokio::time::sleep(Duration::from_secs(AttachFlow::LIFE_SECS)).await;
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
#[tokio::test(start_paused = true)]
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

/// The new account's tasks and the cloud home's registration each need a
/// token at once. One ask gets it for them all, as each spends the budget
/// of tokens that lexe.bot keeps for the account key, which the account's
/// other devices share.
#[tokio::test(start_paused = true)]
async fn asks_once_for_a_new_accounts_token() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().hold_bot_auth = true;
    sign_up(&client, &mut watch).await;
    // Meanwhile, the account's tasks need the token too.
    tokio::time::sleep(Duration::from_millis(100)).await;

    platform.servers().hold_bot_auth = false;
    servers_hold(&platform, "the cloud home", |s| !s.homes.is_empty()).await;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
    assert_eq!(token_asks(&platform), 1);
}

/// Whether the credit history's read ended, and found the history.
fn history_read(w: &Watch) -> bool {
    w.credit_history
        .as_ref()
        .is_some_and(|h| !h.loading && h.error.is_none())
}

/// The sign-in to lexe.cloud, and the grant that sign-up hands lexe.bot,
/// are signed for the site of lexe.cloud's URL, which the fake lexe.cloud
/// answers to alone.
#[tokio::test(start_paused = true)]
async fn lexe_clouds_requests_name_the_site_of_its_url() {
    let config = Config {
        cloud_url: "http://Cloud.Test:8080".to_owned(),
        ..config()
    };
    let (client, platform) = client_with(config);
    let site = "cloud.test:8080".parse::<SiteName>().unwrap();
    platform.servers().cloud_site = Some(site);
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    assert!(platform.servers().cloud_user.is_some());

    let home = cloud_home(&platform).await;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    let urls = &platform.servers().urls;
    let sign_in = "http://Cloud.Test:8080/api/v1/auth";
    assert!(urls.iter().any(|url| url == sign_in), "{urls:?}");
}
