//! The account's credit: its balance, which the homes' poll reads and some
//! events read at once, and its history, which a UI reads a page at a time.

use lexe_bot_core::{
    api::{
        Account as BotAccount, CreditsQuery, CreditsResponse, FreeStatus,
        Offer, PayMethods, PlanStatus, WalletStatus,
    },
    ids::AccountNumber,
};
use serde::{Deserialize, Serialize};

use crate::{
    account::{CreditRead, Credits, SignInRead},
    remote::{Ctx, TaskError},
};

impl Ctx {
    /// What the device keeps of the account's credit, as its last read
    /// found it, to show from the next unlock until that session's first
    /// read.
    pub(super) const CREDIT: &str = "credit";

    /// Reads the account from the server, and shows its credit and email,
    /// which the device keeps too, and what a cloud home can connect. A
    /// read that finds the free tier's day paused for want of a sign-in
    /// mints a token for it, as
    /// [`crate::account::AccountState::sign_in_read`] says, and reads
    /// again: a mint notes the device's sign-in, which ends the pause.
    /// Until then the credit shown stays, and a failed mint fails the read.
    pub(super) async fn read_bot_account(
        &self,
    ) -> Result<BotAccount, TaskError> {
        let (found, read) = self.read_bot_account_once().await?;
        if read != SignInRead::Mints {
            return Ok(found);
        }
        let minted = self.mint_again().await;
        self.update_account(|a| a.state.sign_in_mint_ended(minted.is_ok()));
        minted?;
        let (found, _) = self.read_bot_account_once().await?;
        Ok(found)
    }

    /// Reads the account once, as [`Self::read_bot_account`] does, and what
    /// it did with the credit it found.
    async fn read_bot_account_once(
        &self,
    ) -> Result<(BotAccount, SignInRead), TaskError> {
        let token = self.token().await?;
        let reads = self.lock().account_reads.clone();
        let _reading = reads.lock().await;
        self.check_current()?;
        let found = self.bot.get::<BotAccount>("/account", Some(&token));
        let found = found.await?;
        let read = self.update_account(|account| {
            // The email follows lexe.bot's, which another device or a reset
            // may change.
            account.email = found.email.clone();
            account.email_refused =
                found.email.is_some() && found.email_refused;
            account.no_recovery_code = found.no_recovery_code;
            account.state.cloud_connectable = Some(found.connect.clone());
            let credits = Credits::from(&found);
            let read = account.state.sign_in_read(&credits);
            let taken = match read {
                SignInRead::Takes => account.state.read_credit(credits),
                SignInRead::Mints | SignInRead::Waits => CreditRead::default(),
            };
            (taken, read)
        });
        let (taken, read) =
            read.unwrap_or((CreditRead::default(), SignInRead::Takes));
        self.credit_read(taken);
        self.email_read(&found.email);
        Ok((found, read))
    }

    /// The credit the device kept for `account`, if any. One that doesn't
    /// parse, or another account's, is as if none was kept.
    pub(super) async fn kept_credit(
        &self,
        account: AccountNumber,
    ) -> Result<Option<Credits>, TaskError> {
        let Some(json) = self.platform.load(Self::CREDIT.into()).await? else {
            return Ok(None);
        };
        match serde_json::from_slice::<KeptCredit>(&json) {
            Ok(kept) if kept.account == account =>
                return Ok(Some(kept.into())),
            Ok(_) => tracing::warn!("Ignored another account's kept credit"),
            Err(e) => tracing::warn!("Ignored an unreadable kept credit: {e}"),
        }
        Ok(None)
    }

    /// Reads the credit again, then wakes each cloud home that asked for the
    /// read or while it was under way, as [`Ctx::wake_unless_starting`], if
    /// the account may spend.
    pub(super) async fn wake_after_read(&self) {
        let _ = self.read_bot_account().await;
        let homes = self.update_account(|a| a.state.take_read_wakes());
        for (home, make) in homes.unwrap_or_default() {
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move {
                ctx.wake_unless_starting(home, make).await
            }));
        }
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
        let taken = self.update_account(|account| {
            account.state.credits_read(read, first, page)
        });
        self.credit_read(taken.unwrap_or_default());
    }

    /// Lets the homes that a read of the credit showed asleep again start
    /// afresh, wakes those it says, and keeps the credit if it changed.
    fn credit_read(&self, read: CreditRead) {
        let CreditRead { asleep, keep, wake } = read;
        if !asleep.is_empty() {
            self.lock()
                .failed_starts
                .retain(|home| !asleep.contains(home));
        }
        for home in wake {
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move {
                ctx.wake_unless_starting(home, true).await
            }));
        }
        if let Some(credits) = keep {
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move {
                if let Err(e) = ctx.keep_credit(credits).await {
                    tracing::warn!("Couldn't keep the credit: {e}");
                }
            }));
        }
    }

    /// Keeps `credits` on the device, as this task's account's.
    async fn keep_credit(&self, credits: Credits) -> Result<(), TaskError> {
        let kept = self.read_account(|a| KeptCredit::of(a.number, credits))?;
        self.keep_json(Self::CREDIT, Some(&kept)).await
    }
}

/// The account's credit as a read found it, which the device keeps with
/// the account it is of.
#[derive(Serialize, Deserialize)]
pub(super) struct KeptCredit {
    pub account: AccountNumber,
    pub balance_micro: i64,
    pub spendable_micro: i64,
    pub plan: Option<PlanStatus>,
    /// None in one kept by a version before the free tier.
    #[serde(default)]
    pub free: Option<FreeStatus>,
    pub offer: Offer,
    pub wallet: Option<WalletStatus>,
    /// None in one kept by a version before several methods.
    #[serde(default)]
    pub methods: PayMethods,
}

impl KeptCredit {
    fn of(account: AccountNumber, credits: Credits) -> Self {
        Self {
            account,
            balance_micro: credits.balance_micro,
            spendable_micro: credits.spendable_micro,
            plan: credits.plan,
            free: credits.free,
            offer: credits.offer,
            wallet: credits.wallet,
            methods: credits.methods,
        }
    }
}

impl From<KeptCredit> for Credits {
    fn from(kept: KeptCredit) -> Self {
        Self {
            balance_micro: kept.balance_micro,
            spendable_micro: kept.spendable_micro,
            plan: kept.plan,
            free: kept.free,
            offer: kept.offer,
            wallet: kept.wallet,
            methods: kept.methods,
        }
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
