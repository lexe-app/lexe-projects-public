//! The tokens a device mints with keys that aren't the client's yet, for a
//! request or two of a sign-in by email, a recovery or a sign-up sent
//! again: lexe.bot is asked to end each once the step is done, whether it
//! went through or failed.

use super::*;

/// The tokens lexe.bot has, and how many it ended.
fn tokens(platform: &TestPlatform) -> (BTreeMap<String, Bearer>, usize) {
    let servers = platform.servers();
    (servers.tokens.clone(), servers.ended_tokens.len())
}

/// Waits until lexe.bot ended one token past the `ended` it had ended, one
/// it didn't have in `minted`.
async fn ends_one(
    platform: &TestPlatform,
    (minted, ended): (BTreeMap<String, Bearer>, usize),
) {
    let more = |s: &Servers| s.ended_tokens.len() > ended;
    servers_hold(platform, "a token ended", more).await;
    let servers = platform.servers();
    let [token] = &servers.ended_tokens[ended..] else {
        panic!("{:?}", servers.ended_tokens.len() - ended);
    };
    assert!(!minted.contains_key(token));
}

fn live(w: &Watch) -> bool {
    w.sync() == Some(&SyncState::Live)
}

/// A sign-in by email ends the token it reads the account with, whether
/// the read fails or it signs in, and the session goes on with its own.
#[tokio::test(start_paused = true)]
async fn a_sign_in_by_email_ends_its_token() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    let task = CodeTask::SignIn;
    for fails in [true, false] {
        let before = tokens(&platform);
        platform.servers().refuse_account_reads = u32::from(fails);
        client.dispatch(sign_in_as(EMAIL, PASSWORD));
        watch.until("awaiting", awaiting(task, EMAIL, None)).await;
        client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
        match fails {
            true => watch.until("failed", signed_out(false)).await,
            false => watch.until("signed in", Watch::ready).await,
        }
        ends_one(&platform, before).await;
    }
    watch.until("live", live).await;
}

/// A recovery ends the token it reads the account and sets the password
/// with, whether the read fails or it recovers, and the session goes on
/// with its own.
#[tokio::test(start_paused = true)]
async fn a_recovery_ends_its_token() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let code = sign_up(&client, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    for fails in [true, false] {
        let before = tokens(&platform);
        platform.servers().refuse_account_reads = u32::from(fails);
        client.dispatch(Intent::Recover {
            code: Secret::new(code.expose()),
            password: Secret::new("a brand new passphrase, quite long"),
        });
        match fails {
            true => watch.until("failed", signed_out(false)).await,
            false => watch.until("recovered", Watch::ready).await,
        }
        ends_one(&platform, before).await;
    }
    watch.until("live", live).await;
}

/// A sign-up whose answer was lost, sent again, ends the token it asks for
/// the account it made with, whether that read fails or finds it, and the
/// session goes on with its own.
#[tokio::test(start_paused = true)]
async fn a_sign_up_sent_again_ends_its_token() {
    let (client, platform) = client();
    platform.servers().lose_signup_answer = true;
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let sign_up = || Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: None,
    };
    // Unfinished, as the network failed or as lexe.bot refused.
    let unfinished = |network: bool| {
        move |w: &Watch| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished: true,
                ..
            }) => (error.kind == ErrorKind::Network) == network,
            _ => false,
        }
    };
    client.dispatch(sign_up());
    watch.until("the lost answer", unfinished(true)).await;

    for fails in [true, false] {
        let before = tokens(&platform);
        platform.servers().refuse_account_reads = u32::from(fails);
        client.dispatch(sign_up());
        match fails {
            true => watch.until("failed", unfinished(false)).await,
            false =>
                watch
                    .until("the code", |w| {
                        matches!(
                            w.session,
                            Some(SessionView::RecoveryCode { .. })
                        )
                    })
                    .await,
        }
        ends_one(&platform, before).await;
    }
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    watch.until("live", live).await;
}
