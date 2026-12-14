//! Erasing a deleted chat: what the account shows of it, and the purges a
//! device sends and takes.

use super::*;

/// Whether the account's view says that deleting a chat erases it.
fn erases(w: &Watch) -> Option<bool> {
    match &w.session {
        Some(SessionView::Ready { account }) => Some(account.erases),
        _ => None,
    }
}

/// The account says whether lexe.bot erases deleted chats as the log's
/// reads and its live socket say: not until one says so, and no longer
/// once one doesn't.
#[tokio::test]
async fn the_account_says_whether_chats_are_erased() {
    let (_client, platform, mut watch) = signed_up().await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(erases(&watch), Some(false));

    // The socket closes, and the next connection's read says it.
    for erasing in [true, false] {
        {
            let mut servers = platform.servers();
            servers.erases = erasing;
            servers.live.clear();
        }
        watch
            .until("the flag", |w| erases(w) == Some(erasing))
            .await;
    }
}
