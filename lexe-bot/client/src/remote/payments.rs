//! Paying: on Stripe's pages, a checkout for the plan or a top-up, which the
//! server starts, then reads back from Stripe each time this client reads
//! it; by the connected wallet, which the server charges, answering within
//! about 20 seconds with the payment as it is; by a Lightning invoice, for a
//! top-up; and the Customer Portal. Only the server's word marks a payment
//! paid, and no wait fails one.
//!
//! The server limits the payment routes to 20 calls a minute an account,
//! from all its devices, refilled one every 3 seconds; each read of a pending
//! payment also calls Stripe or the server's node. So a payment is read every
//! [`Ctx::PAYMENT_POLL`], and a charge every [`Ctx::CHARGE_SLOW_POLL`] once
//! it has taken [`Ctx::CHARGE_SLOW_AFTER`]; and on `check_payment` at once,
//! though no sooner than [`Ctx::PAYMENT_MIN_GAP`] after the last read. After
//! a refusal for the limit, the next read waits [`Ctx::PAYMENT_LIMITED`].
//!
//! An invoice for a top-up, which any wallet pays, is read as a page is. It
//! shows expired once it expires, by this device's clock, but is read
//! through [`Ctx::PAYMENT_GRACE`], so that a payment the server says came in
//! time still shows paid.
//!
//! A charge of the wallet whose answer is lost may have gone through, so it
//! is asked again as it was, which the server charges once: a top-up by its
//! idempotency key, which the device keeps until an answer, so that it may
//! be asked again after a restart; and the plan by its one pending payment.

use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::{
    StreamExt,
    future::{self, Either},
};
use lexe_bot_core::{
    api::{
        BotErrorKind, Empty, PayMethod, PayMethods, Payment, PaymentPurpose,
        PaymentState as WireState, PlanMethodRequest, PortalResponse, Renewal,
        RenewalRequest, TopUpRequest,
    },
    ids::AccountNumber,
};
use serde::{Deserialize, Serialize};

use crate::{
    account::Purchase,
    remote::{Ctx, TaskError},
    view::{PaymentState, PortalView},
};

impl Ctx {
    /// How often a payment whose page is open, or a charge, is read.
    pub(super) const PAYMENT_POLL: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(10),
    };
    /// After how long a charge is read less often, and how often then.
    const CHARGE_SLOW_AFTER: Duration = match cfg!(test) {
        true => Duration::from_secs(3),
        false => Duration::from_secs(2 * 60),
    };
    const CHARGE_SLOW_POLL: Duration = match cfg!(test) {
        true => Duration::from_secs(4),
        false => Duration::from_secs(60),
    };
    /// The least time between two reads that `check_payment` keeps to.
    const PAYMENT_MIN_GAP: Duration = match cfg!(test) {
        true => Duration::from_millis(200),
        false => Duration::from_secs(3),
    };
    /// How long the next read waits once the server's limit refused one:
    /// as long as its bucket takes to fill.
    pub(super) const PAYMENT_LIMITED: Duration = match cfg!(test) {
        true => Duration::from_secs(3),
        false => Duration::from_secs(60),
    };
    /// How long past its page's close or its invoice's expiry a payment the
    /// server still has as pending is read.
    pub(super) const PAYMENT_GRACE: Duration = match cfg!(test) {
        true => Duration::from_millis(500),
        false => Duration::from_secs(5 * 60),
    };
    /// The waits before each ask again of a charge of the wallet that went
    /// unanswered.
    const ASK_AGAIN: [Duration; 2] = match cfg!(test) {
        true => [Duration::from_millis(100), Duration::from_millis(300)],
        false => [Duration::from_secs(2), Duration::from_secs(8)],
    };
    /// What the device keeps of a charge of the wallet for a top-up, from
    /// before it is asked until an answer: the request, with its key.
    pub(super) const TOP_UP: &str = "wallet-top-up";

    /// Asks for payment `n`, `purchase`. Then reads it until it settles, or
    /// is no longer shown, at once for each of `checks`; or, if another
    /// payment is under way, which the server names, reads that one.
    pub(super) async fn pay(
        &self,
        n: u64,
        purchase: Purchase,
        checks: UnboundedReceiver<()>,
    ) {
        let kept = match &purchase {
            Purchase::TopUp(top_up) if top_up.idempotency_key.is_some() =>
                Some(top_up),
            _ => None,
        };
        if let Some(top_up) = kept
            && let Err(e) = self.keep_top_up(top_up).await
        {
            return self.payment_failed(n, e);
        }
        let asked = self.ask(n, &purchase).await;
        let unanswered = matches!(&asked, Err(e) if e.unanswered());
        if let Some(top_up) = kept
            && !unanswered
        {
            self.forget_top_up(top_up).await;
        }
        match asked {
            Ok(Some(payment)) =>
                self.follow_payment(n, payment.id, Some(payment), checks)
                    .await,
            Ok(None) => (),
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::PaymentPending)
                    && let Some(id) = e.payment_id() =>
            {
                self.update_account(|account| {
                    account.state.show_payment(n, PaymentState::Charging);
                });
                self.follow_payment(n, id, None, checks).await;
            }
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::CardSubscription)
                    && matches!(purchase, Purchase::Checkout(_)) =>
            {
                self.update_account(|account| {
                    account.state.card_subscription(n);
                });
                self.refresh_credit();
            }
            // It may have gone through: only the server can say.
            Err(_) if unanswered && purchase.method() == PayMethod::Wallet => {
                let unconfirmed =
                    PaymentState::Unconfirmed { cant_check: false };
                self.update_account(|account| {
                    account.state.show_payment(n, unconfirmed);
                });
            }
            // A failed try at what the plan owes changes its failure.
            Err(e) => {
                self.payment_failed(n, e);
                if purchase.for_plan() {
                    self.refresh_credit();
                }
            }
        }
    }

    /// Asks for payment `n`, `purchase`, and again after each of
    /// [`Self::ASK_AGAIN`] while a charge of a wallet goes unanswered. A
    /// retry of what the plan owes is asked again only once a read of the
    /// account finds it still due: else it was paid, or nothing is due, and
    /// this answers `None`.
    async fn ask(
        &self,
        n: u64,
        purchase: &Purchase,
    ) -> Result<Option<Payment>, TaskError> {
        let by_wallet = purchase.method() == PayMethod::Wallet;
        let mut waits = Self::ASK_AGAIN.iter().filter(|_| by_wallet);
        loop {
            let again =
                self.update_account(|account| account.state.payment_asked(n));
            let asked = async {
                if again == Some(true) && matches!(purchase, Purchase::Retry(_))
                {
                    self.read_bot_account().await?;
                    let settled = self.update_account(|account| {
                        account.state.retry_settled(n)
                    });
                    if settled.unwrap_or(true) {
                        return Ok(None);
                    }
                }
                let token = self.token().await?;
                let payment = match purchase {
                    Purchase::Checkout(plan) | Purchase::Plan(plan) =>
                        self.bot
                            .post("/plan/checkout", plan, Some(&token))
                            .await?,
                    Purchase::TopUp(top_up) =>
                        self.bot.post("/topups", top_up, Some(&token)).await?,
                    Purchase::Card(card) =>
                        self.bot.post("/card", card, Some(&token)).await?,
                    Purchase::Retry(_) =>
                        self.bot
                            .post("/plan/retry", &Empty {}, Some(&token))
                            .await?,
                };
                Ok::<_, TaskError>(Some(payment))
            };
            match (asked.await, waits.next()) {
                (Err(e), Some(wait)) if e.unanswered() =>
                    self.platform.sleep(*wait).await,
                (asked, _) => return asked,
            }
        }
    }

    /// Shows payment `n` failed, as `error` says.
    fn payment_failed(&self, n: u64, error: TaskError) {
        let failed = PaymentState::failed(error.view());
        self.update_account(|account| account.state.show_payment(n, failed));
    }

    /// Keeps `top_up`, a charge of the wallet not yet answered, for this
    /// account.
    async fn keep_top_up(
        &self,
        top_up: &TopUpRequest,
    ) -> Result<(), TaskError> {
        let kept = KeptTopUp {
            account: self.read_account(|account| account.number)?,
            top_up: top_up.clone(),
        };
        self.keep_json(Self::TOP_UP, Some(&kept)).await
    }

    /// Forgets `top_up`, this account's, once it is answered or dismissed,
    /// unless a later one replaced it.
    pub(super) async fn forget_top_up(&self, top_up: &TopUpRequest) {
        let Ok(account) = self.read_account(|account| account.number) else {
            return;
        };
        if let Ok(Some(kept)) = self.kept_top_up(account).await
            && kept == *top_up
            && let Err(e) =
                self.keep_json::<KeptTopUp>(Self::TOP_UP, None).await
        {
            tracing::warn!("Couldn't forget a top-up: {e}");
        }
    }

    /// The charge of the wallet for a top-up that the device keeps as
    /// unanswered for `account`, if any. One kept for another account is
    /// dropped, so that it is never asked again.
    pub(super) async fn kept_top_up(
        &self,
        account: AccountNumber,
    ) -> Result<Option<TopUpRequest>, TaskError> {
        let Some(json) = self.platform.load(Self::TOP_UP.into()).await? else {
            return Ok(None);
        };
        match serde_json::from_slice::<KeptTopUp>(&json) {
            Ok(kept) if kept.account == account =>
                return Ok(Some(kept.top_up)),
            Ok(_) => tracing::warn!("Dropped a kept top-up of another account"),
            Err(e) =>
                tracing::warn!("Dropped a kept top-up that doesn't parse: {e}"),
        }
        self.keep_json::<KeptTopUp>(Self::TOP_UP, None).await?;
        Ok(None)
    }

    /// Shows payment `n`, `id` at the server, as the server first said it,
    /// if it did, then reads it until it settles: once paid, the credit is
    /// read again, and the history too if it is open.
    async fn follow_payment(
        &self,
        n: u64,
        id: i64,
        mut payment: Option<Payment>,
        mut checks: UnboundedReceiver<()>,
    ) {
        let started = self.platform.now_ms();
        let mut last_read = started;
        let mut limited = false;
        let mut shown = None;
        // Nothing is known of a payment another started: read it at once.
        let mut read_now = payment.is_none();
        loop {
            // The account is touched only when the payment changes.
            if let Some(payment) = &payment
                && shown.as_ref() != Some(payment)
            {
                let paid = self.update_account(|account| {
                    account.state.payment_read(n, payment.clone())
                });
                match paid {
                    None => return,
                    Some(true) => return self.read_credit_again().await,
                    Some(false) => shown = Some(payment.clone()),
                }
                // A failed try at what the plan owes changes its failure.
                if payment.state == WireState::Failed
                    && payment.purpose == PaymentPurpose::Plan
                {
                    self.refresh_credit();
                }
            }
            if payment
                .as_ref()
                .is_some_and(|p| p.state != WireState::Pending)
            {
                return;
            }

            // Once the limit refused a read, a check doesn't hurry the next;
            // a charge that has taken a while is read less often.
            let charge = payment
                .as_ref()
                .is_some_and(|payment| payment.method == PayMethod::Wallet);
            let millis = |duration: Duration| duration.as_millis() as u64;
            let taken = self.platform.now_ms().saturating_sub(started);
            let slow = charge && taken > millis(Self::CHARGE_SLOW_AFTER);
            let (wait, min_gap) = match (limited, slow) {
                (true, _) => (Self::PAYMENT_LIMITED, Self::PAYMENT_LIMITED),
                (false, true) =>
                    (Self::CHARGE_SLOW_POLL, Self::PAYMENT_MIN_GAP),
                (false, false) => (Self::PAYMENT_POLL, Self::PAYMENT_MIN_GAP),
            };
            if !std::mem::take(&mut read_now) {
                self.wait_to_read(last_read, wait, min_gap, &mut checks)
                    .await;
            }
            let state =
                self.read_account(|a| a.state.payment_state(n).cloned());
            let Ok(Some(state)) = state else {
                return;
            };
            let invoice = payment
                .as_ref()
                .is_some_and(|payment| payment.method == PayMethod::Invoice);
            // When its page closes or its invoice expires, in unix seconds.
            let closes_at = match &state {
                PaymentState::Ready { expires_at, .. }
                | PaymentState::Invoice { expires_at, .. } => Some(*expires_at),
                PaymentState::Charging => None,
                // An invoice shown expired is read through the grace, as one
                // paid in time may yet show paid.
                PaymentState::Expired if invoice =>
                    payment.as_ref().and_then(|payment| payment.expires_at),
                _ => return,
            };
            // A page shows expired past the grace, and an invoice once it
            // expires; neither is read past the grace.
            let now = self.platform.now_ms();
            let past = |after: u64| {
                closes_at
                    .is_some_and(|closes_at| now > closes_at * 1000 + after)
            };
            let grace = millis(Self::PAYMENT_GRACE);
            let expired = past(if invoice { 0 } else { grace });
            if expired && state != PaymentState::Expired {
                self.update_account(|account| {
                    account.state.show_payment(n, PaymentState::Expired);
                });
            }
            if past(grace) {
                return;
            }

            last_read = self.platform.now_ms();
            limited = false;
            let read = async {
                let token = self.token().await?;
                let path = format!("/payments/{id}");
                Ok::<Payment, TaskError>(
                    self.bot.get(&path, Some(&token)).await?,
                )
            };
            match read.await {
                Ok(read) => payment = Some(read),
                // Read again later: a failed read isn't a failed payment.
                Err(TaskError::Api(e))
                    if e.bot_kind() == Some(BotErrorKind::RateLimited) =>
                    limited = true,
                Err(TaskError::Stopped) => return,
                Err(_) => (),
            }
        }
    }

    /// Waits until `wait` after `last_read`, in unix milliseconds, or once a
    /// check comes, until `min_gap` after it.
    async fn wait_to_read(
        &self,
        last_read: u64,
        wait: Duration,
        min_gap: Duration,
        checks: &mut UnboundedReceiver<()>,
    ) {
        // Checks sent before now were answered by the last read.
        while checks.try_recv().is_ok() {}

        let millis = |duration: Duration| duration.as_millis() as u64;
        let mut until = last_read + millis(wait);
        loop {
            let left = until.saturating_sub(self.platform.now_ms());
            if left == 0 {
                return;
            }
            let sleep = self.platform.sleep(Duration::from_millis(left));
            match future::select(sleep, checks.next()).await {
                Either::Left(((), _)) => return,
                Either::Right((Some(()), _)) =>
                    until = until.min(last_read + millis(min_gap)),
                // No more checks: the rest of the wait.
                Either::Right((None, sleep)) => return sleep.await,
            }
        }
    }

    /// Reads the credit again once a payment is paid, and the history's
    /// first page if a UI has it open.
    async fn read_credit_again(&self) {
        self.refresh_credit();
        let read = self.update_account(|account| {
            let state = &mut account.state;
            state.credit_history.is_some().then(|| state.read_credits())
        });
        if let Some(Some(read)) = read {
            self.read_credit_page(read, None).await;
        }
    }

    /// Asks for the Customer Portal's page, which `open_portal` shows.
    pub(super) async fn open_portal(&self) {
        let portal = async {
            let token = self.token().await?;
            let path = "/plan/portal";
            let portal = self.bot.post::<_, PortalResponse>(
                path,
                &Empty {},
                Some(&token),
            );
            Ok::<_, TaskError>(portal.await?)
        };
        let portal = match portal.await {
            Ok(portal) => PortalView::Ready { url: portal.url },
            Err(e) => PortalView::Failed { error: e.view() },
        };
        self.update_account(|account| {
            let state = &mut account.state;
            if state.portal == Some(PortalView::Starting) {
                state.portal = Some(portal);
            }
        });
    }

    /// Stops or resumes the plan's renewal, a change.
    pub(super) async fn set_renewal(&self, renews: bool) {
        let set = async {
            let token = self.token().await?;
            let body = RenewalRequest { renews };
            let set = self.bot.put::<_, Renewal>(
                "/plan/renewal",
                &body,
                Some(&token),
            );
            set.await?;
            Ok::<_, TaskError>(())
        };
        self.change_made(set.await).await;
    }

    /// Picks what pays for the plan, as `request` says, a change.
    pub(super) async fn set_plan_method(&self, request: PlanMethodRequest) {
        let set = async {
            let token = self.token().await?;
            let set = self.bot.put::<_, PayMethods>(
                "/plan/method",
                &request,
                Some(&token),
            );
            set.await?;
            Ok::<_, TaskError>(())
        };
        self.change_made(set.await).await;
    }

    /// Ends the change shown, as the server answered it, once the account
    /// is read again: a refusal shows the server's words.
    pub(super) async fn change_made(&self, made: Result<(), TaskError>) {
        if let Err(e) = made {
            self.error(e);
        }
        let _ = self.read_bot_account().await;
        self.update_account(|account| account.state.changing = None);
    }
}

/// A charge of the wallet for a top-up, which the device keeps until it is
/// answered, with the account that asked for it.
#[derive(Serialize, Deserialize)]
pub(super) struct KeptTopUp {
    pub account: AccountNumber,
    pub top_up: TopUpRequest,
}
