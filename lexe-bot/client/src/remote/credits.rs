//! The account's credit: its balance, which the homes' poll reads and some
//! events read at once, and its history, which a UI reads a page at a time.

use lexe_bot_core::{
    api::{Account as BotAccount, CreditsQuery, CreditsResponse},
    ids::HomeId,
};

use crate::{
    account::Credits,
    remote::{Ctx, TaskError},
};

impl Ctx {
    /// Reads the account from the server, and shows its credit and email.
    pub(super) async fn read_bot_account(
        &self,
    ) -> Result<BotAccount, TaskError> {
        let token = self.token().await?;
        let found = self.bot.get::<BotAccount>("/account", Some(&token));
        let found = found.await?;
        let credits = Credits::from(&found);
        let asleep = self.update_account(|account| {
            // The email follows lexe.bot's, which another device may change.
            account.email = found.email.clone();
            account.state.read_credit(credits)
        });
        self.refusal_ended(asleep.unwrap_or_default());
        Ok(found)
    }

    /// Reads the account's credit at once, beside the homes' poll. A failed
    /// read shows no error, and keeps the last credit until the next read.
    pub(super) fn refresh_credit(&self) {
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            let _ = ctx.read_bot_account().await;
        }));
    }

    /// Reads a page of the credit history for read `read`: the first, or the
    /// one after `before`, which the server gave and which is opaque.
    pub(super) async fn read_credit_page(
        &self,
        read: u64,
        before: Option<String>,
    ) {
        let first = before.is_none();
        let page = async {
            let token = self.token().await?;
            let limit = CreditsQuery::DEFAULT_LIMIT;
            let mut path = format!("/credits?limit={limit}");
            if let Some(before) = &before {
                let before = helpers::query_value(before);
                path.push_str(&format!("&before={before}"));
            }
            let page = self.bot.get::<CreditsResponse>(&path, Some(&token));
            Ok::<_, TaskError>(page.await?)
        };
        let page = page.await.map_err(|e| e.view());
        let asleep = self.update_account(|account| {
            account.state.credits_read(read, first, page)
        });
        self.refusal_ended(asleep.unwrap_or_default());
    }

    /// Lets `homes`, which a wake refused for want of credit failed, start
    /// afresh once a read found the account may spend more, and wakes the
    /// one focus wakes.
    fn refusal_ended(&self, homes: Vec<HomeId>) {
        if homes.is_empty() {
            return;
        }
        self.lock()
            .failed_starts
            .retain(|home| !homes.contains(home));
        let focused = self.read_account(|a| a.state.focused_home());
        let Some(home) = focused.ok().flatten().filter(|h| homes.contains(h))
        else {
            return;
        };
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move { ctx.wake(home, true).await }));
    }
}

mod helpers {
    /// `value`, percent-encoded for a URL's query, all but the unreserved
    /// characters escaped.
    pub(super) fn query_value(value: &str) -> String {
        let mut encoded = String::with_capacity(value.len());
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z'
                | b'a'..=b'z'
                | b'0'..=b'9'
                | b'-'
                | b'.'
                | b'_'
                | b'~' => encoded.push(byte as char),
                _ => encoded.push_str(&format!("%{byte:02X}")),
            }
        }
        encoded
    }
}
