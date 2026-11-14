//! The account's credit: its balance, which the homes' poll reads, and its
//! history, which a UI reads a page at a time.

use lexe_bot_core::api::{
    Account as BotAccount, CreditsQuery, CreditsResponse,
};

use crate::{
    remote::{Ctx, TaskError},
    view::CreditsView,
};

impl Ctx {
    /// Reads the account's credit from the server.
    pub(super) async fn read_credit(&self) -> Result<(), TaskError> {
        let token = self.token().await?;
        let account = self.bot.get::<BotAccount>("/account", Some(&token));
        let balance_micro = account.await?.balance_micro;
        self.update_account(|account| {
            account.state.credits = Some(CreditsView::new(balance_micro));
        });
        Ok(())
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
        self.update_account(|account| {
            account.state.credits_read(read, first, page);
        });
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
