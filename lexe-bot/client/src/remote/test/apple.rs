//! The iPhone app's purchases through Apple, which lexe.bot applies.

use super::*;

/// Purchases go to lexe.bot in calls of 10, each answered in order, one it
/// can't read yet as `Unread` and one of an outcome this version doesn't
/// know as `Unknown`, and the account is read after them, so the credit
/// they added shows.
#[tokio::test(start_paused = true)]
async fn sends_purchases_in_calls_of_ten() {
    let (client, platform, mut watch) = signed_up().await;
    let balance = platform.servers().balance_micro;

    let named = [
        ("credited", AppleOutcome::Credited),
        ("already", AppleOutcome::Already),
        ("other_account", AppleOutcome::OtherAccount),
        ("sandbox", AppleOutcome::Sandbox),
        ("refused", AppleOutcome::Refused),
        ("unread", AppleOutcome::Unread),
        ("held", AppleOutcome::Unknown),
    ];
    let (sent, answers) = (0..12)
        .map(|n| {
            let (name, outcome) = named[n % named.len()];
            (format!("{name}:{n}"), outcome)
        })
        .unzip::<_, _, Vec<_>, Vec<_>>();
    let outcomes = client.apple_transactions(sent.clone()).await.unwrap();
    assert_eq!(outcomes, answers);
    let calls = platform.servers().apple_calls.clone();
    assert_eq!(calls.iter().map(Vec::len).collect::<Vec<_>>(), [10, 2]);
    assert_eq!(calls.concat(), sent);

    let added = balance + 2_000_000;
    let shown = |w: &Watch| w.credits.as_ref().map(|c| c.balance_micro);
    watch
        .until("the credit added", |w| shown(w) == Some(added))
        .await;
}

/// A refused call fails them all, as does an answer for other than what
/// was sent; and a locked device sends none.
#[tokio::test(start_paused = true)]
async fn a_failed_call_fails_them_all() {
    let (client, platform, _watch) = signed_up().await;
    let sent = vec!["credited:1".to_owned()];

    let words = "Too many purchases at once";
    let (status, error) = refused(413, BotErrorKind::TooLong, words);
    platform.servers().refuse_on =
        Some(("/v1/apple/transactions", status, error));
    let failed = client.apple_transactions(sent.clone()).await;
    assert_eq!(failed, Err(ErrorView::new(ErrorKind::Other, words)));

    platform.servers().refuse_on = None;
    platform.servers().apple_short = true;
    let failed = client.apple_transactions(sent.clone()).await;
    let short = "lexe.bot answered for other purchases than were sent.";
    assert_eq!(failed, Err(ErrorView::new(ErrorKind::Other, short)));

    let (locked, _) = super::client();
    let failed = locked.apple_transactions(sent).await;
    assert_eq!(failed, Err(ErrorView::locked()));
    assert_eq!(platform.servers().apple_calls.len(), 1);
}
