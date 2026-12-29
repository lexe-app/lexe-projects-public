//! A password change, which signs out the account's other devices: each
//! learns of it at its next token, and forgets the account as after a
//! reset. The device that changed it stays in.

use super::*;

const NEW_PASSWORD: &str = "another long and unusual passphrase";

fn live(w: &Watch) -> bool {
    w.sync() == Some(&SyncState::Live)
}

/// The account that `platform` keeps, if any.
async fn kept_account(platform: &TestPlatform) -> Option<Value> {
    let kept = platform.native.load("account".to_owned()).await.unwrap()?;
    Some(serde_json::from_slice(&kept).unwrap())
}

/// The sign-in generation that `platform` keeps of its account, if any.
async fn kept_generation(platform: &TestPlatform) -> Option<u64> {
    kept_account(platform).await?["sign_in_generation"].as_u64()
}

/// Waits until `platform` keeps its account at sign-in `generation`: a
/// change of the password shows before the device has kept it.
async fn generation_kept(platform: &TestPlatform, generation: u64) {
    let kept = async || kept_generation(platform).await == Some(generation);
    poll_until("the change kept", kept).await;
}

/// Waits until lexe.bot ended a token, the only one, which it didn't have
/// in `minted`: the one a device minted to check its change.
async fn probe_ended(
    platform: &TestPlatform,
    minted: &BTreeMap<String, Bearer>,
) {
    let ended = |s: &Servers| !s.ended_tokens.is_empty();
    servers_hold(platform, "the probe's token ended", ended).await;
    let servers = platform.servers();
    let [ended] = servers.ended_tokens.as_slice() else {
        panic!("{:?}", servers.ended_tokens.len());
    };
    assert!(!minted.contains_key(ended));
}

/// The other device is signed out at its next token, saying why, and
/// forgets the account: its sync's next read, which lexe.bot refuses as
/// the change ended its token, has it mint one, whose answer says the
/// change, and whose end it then asks for. The device that changed the
/// password goes on, without a new sign-in.
#[tokio::test(start_paused = true)]
async fn a_change_signs_out_the_other_devices() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (_other, mut other_watch, other) =
        sign_in_elsewhere_with(&platform, number, config()).await;
    other_watch.until("live", live).await;
    watch.until("live", live).await;
    let sockets = platform.servers().live.len();
    let asked = token_asks(&platform);
    // The homes' polls wait, so that the sync alone asks for a token: a
    // task that waits on a mint that signs the device out mints again,
    // unless the sign-out stops it first.
    let (minted, refused) = {
        let mut servers = platform.servers();
        servers.hold_homes = true;
        (servers.tokens.clone(), servers.unauthorized.len())
    };

    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    other_watch
        .until("signed out", forgotten(ErrorView::password_changed()))
        .await;
    assert_eq!(other.native.load("account".to_owned()).await.unwrap(), None);
    let ended = |s: &Servers| !s.ended_tokens.is_empty();
    servers_hold(&platform, "the mint's end", ended).await;
    {
        let servers = platform.servers();
        let [read] = &servers.unauthorized[refused..] else {
            panic!("{:?}", &servers.unauthorized[refused..]);
        };
        assert!(read.starts_with("/v1/log/read"), "{read}");
        let [ended] = servers.ended_tokens.as_slice() else {
            panic!("{:?}", servers.ended_tokens.len());
        };
        assert!(!minted.contains_key(ended));
    }
    // That mint and its end, and nothing of the device that changed it.
    assert_eq!(token_asks(&platform), asked + 2);

    generation_kept(&platform, 1).await;
    poll_until("the live log again", async || {
        platform.servers().live.len() > sockets
    })
    .await;
    watch.until("live", live).await;
    assert!(Watch::ready(&watch));
    let before = platform.servers().urls.len();
    client.dispatch(Intent::OpenCredits);
    poll_until("a request", async || {
        let servers = platform.servers();
        servers.urls[before..]
            .iter()
            .any(|url| url.contains("/v1/credits"))
    })
    .await;
    assert!(Watch::ready(&watch));
}

/// The device that changed the password keeps the token that the change
/// spared: its sockets, which the change closed, open again with it, as
/// lexe.bot counts a socket at the generation it opens at. So it mints
/// none, ends none, and goes on.
#[tokio::test(start_paused = true)]
async fn a_change_keeps_the_token_it_spared() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("live", live).await;
    relay_to_lexebot(&client, &platform).await;
    let mine = |s: &Servers| {
        let tokens = s.tokens.iter();
        let mine = tokens.filter(
            |(_, bearer)| matches!(bearer, Bearer::Bot(of) if *of == number),
        );
        mine.map(|(token, _)| token.clone())
            .collect::<BTreeSet<_>>()
    };
    let asked = token_asks(&platform);
    let (sockets, relays, held) = {
        let servers = platform.servers();
        (servers.live.len(), servers.relays.len(), mine(&servers))
    };

    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    let opened =
        |s: &Servers| s.live.len() > sockets && s.relays.len() > relays;
    servers_hold(&platform, "both sockets again", opened).await;
    watch.until("live", live).await;
    // lexe.bot has no other token of the account, so they opened with it.
    let kept = mine(&platform.servers());
    assert_eq!(kept.len(), 1);
    assert!(held.is_superset(&kept));

    let logged = platform.servers().logs[&number].len();
    client.dispatch(Intent::Send {
        chat: None,
        text: "Written after the change".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    poll_until("appended", async || {
        platform.servers().logs[&number].len() > logged
    })
    .await;
    assert_eq!(token_asks(&platform), asked);
    assert!(platform.servers().ended_tokens.is_empty());
}

/// A device that learns at a mint that the password changed has lexe.bot
/// end the token that mint returned, and no other, apart: it signs out with
/// the notice at once, whether lexe.bot answers the end or not, and a token
/// whose end goes unanswered runs out by itself.
#[tokio::test(start_paused = true)]
async fn a_mint_that_signs_out_ends_its_token() {
    for answers in [true, false] {
        let (client, platform, mut watch) = signed_up().await;
        let number = *platform.servers().accounts.keys().next().unwrap();
        let (other, mut other_watch) =
            sign_in_elsewhere(&platform, number).await;
        other_watch.until("live", live).await;
        other.dispatch(Intent::Lock);
        let lock_ended = |s: &Servers| s.ended_tokens.len() == 1;
        servers_hold(&platform, "the lock's end", lock_ended).await;
        let sockets = platform.servers().live.len();
        change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
        let opened = |s: &Servers| s.live.len() > sockets;
        servers_hold(&platform, "the live log again", opened).await;
        let minted = platform.servers().tokens.clone();
        platform.servers().hold_token_ends = !answers;

        unlock(&other);
        other_watch
            .until("signed out", forgotten(ErrorView::password_changed()))
            .await;
        assert!(other_watch.errors.is_empty(), "{:?}", other_watch.errors);
        // The tokens minted since are the other device's.
        let new = |s: &Servers| {
            let new = s.tokens.keys().filter(|t| !minted.contains_key(*t));
            new.count()
        };
        if answers {
            let ended = |s: &Servers| s.ended_tokens.len() > 1 && new(s) == 0;
            servers_hold(&platform, "its tokens ended", ended).await;
            let servers = platform.servers();
            let ended = &servers.ended_tokens[1..];
            assert!(ended.iter().all(|t| !minted.contains_key(t)));
        } else {
            let servers = platform.servers();
            assert_eq!(servers.ended_tokens.len(), 1);
            assert!(new(&servers) > 0);
        }
    }
}

/// A change the device can't keep still went through: the form says so,
/// the failure shows once, and the session goes on at the new generation.
/// The next start, with the old record, signs out with the notice.
#[tokio::test(start_paused = true)]
async fn a_change_the_device_cant_keep_went_through() {
    let (client, platform, mut watch) = signed_up().await;
    watch.until("live", live).await;
    let sockets = platform.servers().live.len();
    *platform.clearing.stores_failing.lock().unwrap() = Some("account");

    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    watch.until("the failure", disk_failed).await;
    assert_eq!(watch.errors.len(), 1, "{:?}", watch.errors);
    poll_until("the live log again", async || {
        platform.servers().live.len() > sockets
    })
    .await;
    watch.until("live", live).await;
    assert!(Watch::ready(&watch));
    assert_eq!(kept_generation(&platform).await, Some(0));

    *platform.clearing.stores_failing.lock().unwrap() = None;
    drop((client, watch));
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch
        .until("signed out", forgotten(ErrorView::password_changed()))
        .await;
}

/// A lock asked during a change runs once the change lands: the change is
/// kept and said to have worked, with nothing failing, and the new
/// password unlocks.
#[tokio::test(start_paused = true)]
async fn a_lock_during_a_change_keeps_the_change() {
    let (client, platform, mut watch) = signed_up().await;
    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new(NEW_PASSWORD),
    });
    client.dispatch(Intent::Lock);
    watch
        .until("changed", |w| w.password_changed == Some(None))
        .await;
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
    assert_eq!(kept_generation(&platform).await, Some(1));

    client.dispatch(Intent::Unlock {
        password: Secret::new(NEW_PASSWORD),
    });
    watch.until("ready", Watch::ready).await;
    watch.until("live", live).await;
}

/// A change whose answer was lost after it went through is confirmed by
/// the device, which then goes on as if the answer had come: it keeps the
/// new password and generation, and stays in. The token it minted to
/// confirm it is ended.
#[tokio::test(start_paused = true)]
async fn a_change_whose_answer_was_lost_is_confirmed() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("live", live).await;
    platform.servers().lose_password_answer = true;
    let minted = platform.servers().tokens.clone();

    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    assert_eq!(platform.servers().accounts[&number].sign_in_generation, 1);
    generation_kept(&platform, 1).await;
    probe_ended(&platform, &minted).await;
    watch.until("live", live).await;
    relock(&client, &mut watch, NEW_PASSWORD).await;
    watch.until("live", live).await;
}

/// A change whose answer was lost, confirmed by a mint that says the
/// generation the device keeps while `login/start` says the parameters the
/// change sent, as when one still in flight lands between the two reads, is
/// not kept: the device says it failed, and the old password still opens
/// what it keeps.
#[tokio::test(start_paused = true)]
async fn a_change_confirmed_at_the_kept_generation_is_not_kept() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("live", live).await;
    platform.servers().unlanded_password = true;

    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new(NEW_PASSWORD),
    });
    watch
        .until("failed", |w| matches!(w.password_changed, Some(Some(_))))
        .await;
    // Unread, if the mint alone failed the confirmation.
    platform.servers().unlanded_kdf = None;
    assert_eq!(platform.servers().accounts[&number].sign_in_generation, 0);
    // The lock runs once the change has ended, with all it stored.
    relock(&client, &mut watch, PASSWORD).await;
    assert_eq!(kept_generation(&platform).await, Some(0));
    watch.until("live", live).await;
}

/// A change that never landed, its outcome unknown to the device, changes
/// nothing: the device says it failed, and the old password still opens
/// the account. The token it minted to check is ended.
#[tokio::test(start_paused = true)]
async fn a_change_that_never_landed_changes_nothing() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let failure = ("/v1/account/password", 503, unknown_refusal());
    platform.servers().refuse_on = Some(failure);
    let minted = platform.servers().tokens.clone();

    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new(NEW_PASSWORD),
    });
    watch
        .until("failed", |w| matches!(w.password_changed, Some(Some(_))))
        .await;
    platform.servers().refuse_on = None;
    assert_eq!(platform.servers().accounts[&number].sign_in_generation, 0);
    probe_ended(&platform, &minted).await;
    // The lock runs once the change has ended, with all it stored.
    relock(&client, &mut watch, PASSWORD).await;
    assert_eq!(kept_generation(&platform).await, Some(0));
    watch.until("live", live).await;
}

/// Locks `client`, then unlocks it with `password`.
async fn relock(client: &Client, watch: &mut Watch, password: &str) {
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: Secret::new(password),
    });
    watch.until("ready", Watch::ready).await;
}

/// Of two changes close together, the first to reach lexe.bot ends the
/// other device's token, so that one is signed out, and the first's device
/// stays in with its password.
#[tokio::test(start_paused = true)]
async fn two_changes_close_together() {
    let (first, platform, mut first_watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (second, mut second_watch) = sign_in_elsewhere(&platform, number).await;

    let third = "a third long and unusual passphrase";
    for (client, password) in [(&first, NEW_PASSWORD), (&second, third)] {
        client.dispatch(Intent::ChangePassword {
            current: Secret::new(PASSWORD),
            password: Secret::new(password),
        });
    }
    let signed_out = forgotten(ErrorView::password_changed());
    let settled = |w: &Watch| w.password_changed == Some(None) || signed_out(w);
    first_watch.until("the first settled", settled).await;
    second_watch.until("the second settled", settled).await;
    let out = [&first_watch, &second_watch].map(signed_out);
    assert!(out == [false, true] || out == [true, false], "{out:?}");
    let generation = platform.servers().accounts[&number].sign_in_generation;
    assert_eq!(generation, 1);
}

/// A device locked through the change, then unlocked with the old
/// password, which still opens what it keeps, is signed out at its first
/// token: what it wrote while lexe.bot refused it never reaches the log.
#[tokio::test(start_paused = true)]
async fn a_device_unlocked_with_the_old_password_sends_nothing() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;
    other_watch.until("live", live).await;
    let logged = platform.servers().logs[&number].len();
    let appends = || {
        let servers = platform.servers();
        let urls = servers.urls.iter();
        urls.filter(|url| url.ends_with("/v1/log/append")).count()
    };
    let appended = appends();

    platform.servers().refuse_appends = true;
    other.dispatch(Intent::Send {
        chat: None,
        text: "Written offline".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    poll_until("a refused append", async || appends() > appended).await;
    other.dispatch(Intent::Lock);
    other_watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    platform.servers().refuse_appends = false;
    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;

    other.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    other_watch
        .until("signed out", forgotten(ErrorView::password_changed()))
        .await;
    assert_eq!(platform.servers().logs[&number].len(), logged);
}

/// A reset starts the count again, so a change on the device that reset
/// the account, after a change before the reset, leaves it in.
#[tokio::test(start_paused = true)]
async fn a_reset_between_two_changes() {
    let (owner, platform) = client();
    let mut owner_watch = Watch::new(&owner);
    let (_, number) =
        signed_up_with_email(&owner, &platform, &mut owner_watch).await;
    change_password(&owner, &mut owner_watch, PASSWORD, NEW_PASSWORD).await;

    let device = another_device(&platform);
    let client = Client::new(config(), device).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.ask_reset(EMAIL.to_owned()).await.unwrap();
    let token = Secret::new(&platform.servers().links[0].token);
    client.reset(token, Secret::new(PASSWORD)).await.unwrap();
    owner_watch
        .until("told", |w| w.signed_out_with(ErrorKind::AccountReset))
        .await;
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;

    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    watch.until("live", live).await;
    assert!(Watch::ready(&watch));
    let generation = platform.servers().accounts[&number].sign_in_generation;
    assert_eq!(generation, 1);
}

/// A server from before the count says none, which reads as 0: a change
/// goes through, and signs no device out.
#[tokio::test(start_paused = true)]
async fn an_older_server_counts_nothing() {
    let (client, platform, mut watch) = signed_up().await;
    platform.servers().old_server = true;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;

    // Each change draws new parameters, which tell that it was kept.
    let kdf = async || kept_account(&platform).await.unwrap()["kdf"].clone();
    let before = kdf().await;
    change_password(&client, &mut watch, PASSWORD, NEW_PASSWORD).await;
    poll_until("the change kept", async || kdf().await != before).await;
    assert_eq!(kept_generation(&platform).await, Some(0));
    relock(&other, &mut other_watch, PASSWORD).await;
    other_watch.until("live", live).await;
    assert!(Watch::ready(&watch));
}
