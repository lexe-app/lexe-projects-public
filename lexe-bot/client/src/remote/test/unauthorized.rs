//! A 401 from lexe.bot. At a socket's close, it asks the socket to
//! authenticate again, which it does with the token the device holds. At
//! a request of the sync, the token ended or ran out, so the device drops
//! it, unless it holds another by then, for the next request to mint one.

use super::*;

fn live(w: &Watch) -> bool {
    w.sync() == Some(&SyncState::Live)
}

/// The tokens for account keys that lexe.bot has.
fn bot_tokens(platform: &TestPlatform) -> BTreeSet<String> {
    let servers = platform.servers();
    let tokens = servers.tokens.iter();
    let bot = tokens.filter(|(_, bearer)| matches!(bearer, Bearer::Bot(_)));
    bot.map(|(token, _)| token.clone()).collect()
}

/// A relay session closed with a 401 opens again with the token the device
/// holds, which lexe.bot didn't end: the device mints none, and ends none.
#[tokio::test(start_paused = true)]
async fn a_relay_closed_with_401_opens_again_with_its_token() {
    let (client, platform, mut watch) = signed_up().await;
    watch.until("live", live).await;
    relay_to_lexebot(&client, &platform).await;
    let asked = token_asks(&platform);

    let relays = {
        let mut servers = platform.servers();
        for (_, socket) in &mut servers.relays {
            let _ = socket.try_send(ended_close());
        }
        servers.relays.len()
    };
    let opened = |s: &Servers| s.relays.len() > relays;
    servers_hold(&platform, "the relay again", opened).await;
    assert_eq!(token_asks(&platform), asked);
    assert!(platform.servers().ended_tokens.is_empty());
    watch.until("live", live).await;
}

/// A refusal of a request sent with a token that the device replaced
/// since, as one that ran out while the request waited, leaves the newer
/// token alone: the device mints no other and ends none, and the sync,
/// trying again at once, sends what was refused with the newer token.
#[tokio::test(start_paused = true)]
async fn a_refusal_of_an_older_token_leaves_the_newer() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("live", live).await;
    let older = bot_tokens(&platform);
    let logged = platform.servers().logs[&number].len();

    platform.servers().hold_appends = true;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Written as the token runs out".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let held = |s: &Servers| s.held.iter().any(|u| u.ends_with("/log/append"));
    servers_hold(&platform, "the append held", held).await;

    // The token runs out by the device's clock, so a read of the credits
    // mints the next.
    let asked = token_asks(&platform);
    let reads = || {
        let servers = platform.servers();
        let urls = servers.urls.iter();
        urls.filter(|url| url.contains("/v1/credits")).count()
    };
    let read = reads();
    tokio::time::advance(Duration::from_secs(550)).await;
    client.dispatch(Intent::OpenCredits);
    poll_until("a read with the next token", async || reads() > read).await;
    assert_eq!(token_asks(&platform), asked + 1);

    // lexe.bot refuses the append, as the token ran out there too.
    {
        let mut servers = platform.servers();
        servers.tokens.retain(|token, _| !older.contains(token));
        servers.hold_appends = false;
    }
    poll_until("appended", async || {
        platform.servers().logs[&number].len() > logged
    })
    .await;
    assert_eq!(token_asks(&platform), asked + 1);
    let servers = platform.servers();
    assert!(servers.ended_tokens.is_empty());
    assert_eq!(servers.unauthorized, ["/v1/log/append"]);
}

/// A socket closed with a 401 while lexe.bot can't be reached opens again
/// as one closed otherwise does: the sync says it tries again, then goes
/// live once lexe.bot is back, with the token the device holds.
#[tokio::test(start_paused = true)]
async fn a_close_with_401_while_lexe_bot_is_down_opens_again() {
    let (_client, platform, mut watch) = signed_up().await;
    watch.until("live", live).await;
    let asked = token_asks(&platform);

    {
        let mut servers = platform.servers();
        for (_, socket) in &mut servers.live {
            let _ = socket.try_send(ended_close());
        }
        servers.kill_bot(Down::Unanswered);
    }
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    platform.servers().bot_down = None;
    watch.until("live", live).await;
    assert_eq!(token_asks(&platform), asked);
    assert!(platform.servers().ended_tokens.is_empty());
}
