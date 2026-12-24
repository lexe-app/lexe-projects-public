//! Sockets that lexe.bot closes with a refusal that stops nothing, as for a
//! limit: what the sync and a home's session show, and when they try again.

use super::*;

/// lexe.bot's refusal of a socket past the account's limit.
const LIMITED: (BotErrorKind, &str) = (
    BotErrorKind::RateLimited,
    "At most 8 sockets open at a time",
);

/// [`LIMITED`], as the client shows it.
fn limited() -> ErrorView {
    ErrorView::new(ErrorKind::RateLimited, LIMITED.1)
}

/// The close of a socket refused for [`LIMITED`].
fn limited_close() -> SocketMessage {
    close_refused(LIMITED.0, LIMITED.1)
}

/// Asserts that the sockets of `route` were refused at least 3 times, the
/// tries at least 1 s apart, then 2 s, and so on: the least that the
/// jittered backoff waits as it doubles.
fn backed_off(platform: &TestPlatform, route: &str) {
    let tries = platform
        .servers()
        .refused_sockets
        .iter()
        .filter(|(refused, _)| *refused == route)
        .map(|(_, at)| *at)
        .collect::<Vec<_>>();
    let count = tries.len();
    assert!(count >= 3, "{count} tries");
    let mut least = Duration::from_secs(1);
    for pair in tries.windows(2) {
        let apart = pair[1] - pair[0];
        assert!(apart >= least, "{apart:?} apart, under {least:?}");
        least *= 2;
    }
}

/// A live socket that lexe.bot closes with a refusal shows the sync offline
/// with lexe.bot's words, as a refused read does. Each try after it, its
/// socket refused as it opens, shows the same, never live, and comes no
/// sooner than the backoff says, which doubles each time. Once the server
/// takes the socket, the sync is live.
#[tokio::test(start_paused = true)]
async fn backs_off_a_refused_live_log() {
    let (_client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    {
        let mut servers = platform.servers();
        servers.refuse_sockets = Some(LIMITED);
        for (_, socket) in &mut servers.live {
            let _ = socket.try_send(limited_close());
        }
    }
    let offline =
        |w: &Watch| w.sync() == Some(&SyncState::Offline { error: limited() });
    watch.until("offline", offline).await;

    let left = Cell::new(false);
    let watching = watch.until("nothing", |w| {
        left.set(left.get() || !offline(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(20), watching).await;
    assert!(!left.get());
    backed_off(&platform, "/v1/log/live");

    platform.servers().refuse_sockets = None;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
}

/// A live socket that closes with no refusal, as when lexe.bot restarts, is
/// connected again as ever: the sync shows connecting, never offline, and
/// is live again.
#[tokio::test(start_paused = true)]
async fn connects_again_after_a_plain_close() {
    let (_client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    platform.servers().live.clear();

    let offline = Cell::new(false);
    let sync_is = |state: SyncState| {
        let offline = &offline;
        move |w: &Watch| {
            let off = matches!(w.sync(), Some(SyncState::Offline { .. }));
            offline.set(offline.get() || off);
            w.sync() == Some(&state)
        }
    };
    watch
        .until("connecting", sync_is(SyncState::Connecting))
        .await;
    watch.until("live", sync_is(SyncState::Live)).await;
    assert!(!offline.get());
}

/// A relay socket that lexe.bot closes for its limit shows the home
/// unreachable as lexe.bot's server is busy, whether the session was open
/// or its socket is refused as it opens. It shows so through each try,
/// never connecting, and the session tries again no sooner than its
/// backoff says, which doubles each time. A newer limit shows the same
/// words, as the server's own go only to the log, and the session opens
/// once the server takes the socket.
#[tokio::test(start_paused = true)]
async fn backs_off_a_refused_relay() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    // Its `lexebot` leaves too, so that no read of the homes says it is up,
    // which would have the session try again at once.
    {
        let mut servers = platform.servers();
        servers.refuse_sockets = Some(LIMITED);
        for (_, socket) in &mut servers.relays {
            let _ = socket.try_send(limited_close());
        }
        servers.lexebots.remove(&home);
    }
    let busy = ErrorView::server_busy();
    let limited_shown = state_is(home, HomeState::Unreachable { error: busy });
    watch.until("unreachable", &limited_shown).await;

    let left = Cell::new(false);
    let watching = watch.until("nothing", |w| {
        left.set(left.get() || !limited_shown(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(20), watching).await;
    assert!(!left.get());
    backed_off(&platform, "/v1/relay");

    let spent = (BotErrorKind::RateLimited, "Read as much as it may for now");
    platform.servers().refuse_sockets = Some(spent);
    let tries = platform.servers().refused_sockets.len();
    let refused_again = |s: &Servers| s.refused_sockets.len() > tries;
    servers_hold(&platform, "a newer refusal", refused_again).await;
    let watching = watch.until("nothing", |w| {
        left.set(left.get() || !limited_shown(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(1), watching).await;
    assert!(!left.get());

    platform.servers().refuse_sockets = None;
    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
}
