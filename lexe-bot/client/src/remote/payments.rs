//! Paying, on Stripe's pages: a checkout for the plan or a top-up, which the
//! server starts, then reads back from Stripe each time this client reads
//! it; and the Customer Portal. Only the server's word marks a payment paid.
//!
//! The server limits the payment routes to 20 calls a minute an account,
//! from all its devices, refilled one every 3 seconds; each read of a pending
//! payment also calls Stripe. So a payment is read every
//! [`Ctx::PAYMENT_POLL`], and on `check_payment` at once, though no sooner
//! than [`Ctx::PAYMENT_MIN_GAP`] after the last read. After a refusal for the
//! limit, the next read waits [`Ctx::PAYMENT_LIMITED`].

use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::{
    StreamExt,
    future::{self, Either},
};
use lexe_bot_core::api::{
    BotErrorKind, Empty, PayMethod, Payment, PaymentState as WireState,
    PlanCheckoutRequest, PortalResponse, TopUpRequest,
};

use crate::{
    remote::{Ctx, TaskError},
    view::{PaymentState, PortalView},
};

impl Ctx {
    /// How often a payment whose page is open is read.
    pub(super) const PAYMENT_POLL: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(10),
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
    /// How long past its page's close a payment the server still has as
    /// pending is read, before it shows expired.
    pub(super) const PAYMENT_GRACE: Duration = match cfg!(test) {
        true => Duration::from_millis(500),
        false => Duration::from_secs(5 * 60),
    };

    /// Starts payment `n`: the plan's checkout, or a `top_up` of cents. Then
    /// reads it until it settles, or is no longer shown, at once for each of
    /// `checks`.
    pub(super) async fn pay(
        &self,
        n: u64,
        top_up: Option<i64>,
        checks: UnboundedReceiver<()>,
    ) {
        let started = async {
            let token = self.token().await?;
            let method = PayMethod::Card;
            let payment = match top_up {
                None => {
                    let request = PlanCheckoutRequest { method };
                    let path = "/plan/checkout";
                    self.bot.post(path, &request, Some(&token)).await?
                }
                Some(cents) => {
                    let request = TopUpRequest {
                        cents,
                        method,
                        idempotency_key: None,
                    };
                    self.bot.post("/topups", &request, Some(&token)).await?
                }
            };
            Ok::<Payment, TaskError>(payment)
        };
        match started.await {
            Ok(payment) => self.follow_payment(n, payment, checks).await,
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::CardSubscription) =>
            {
                self.update_account(|account| {
                    account.state.card_subscription(n);
                });
                self.refresh_credit();
            }
            Err(e) => {
                let error = e.view();
                self.update_account(|account| {
                    let failed = PaymentState::Failed { error };
                    account.state.payment_ended(n, failed);
                });
            }
        }
    }

    /// Shows payment `n` as the server first said it, then reads it until it
    /// settles: once paid, the credit is read again, and the history too if
    /// it is open.
    async fn follow_payment(
        &self,
        n: u64,
        mut payment: Payment,
        mut checks: UnboundedReceiver<()>,
    ) {
        let mut last_read = self.platform.now_ms();
        let mut limited = false;
        let mut shown = None;
        loop {
            // The account is touched only when the payment changes.
            if shown.as_ref() != Some(&payment) {
                let paid = self.update_account(|account| {
                    account.state.payment_read(n, payment.clone())
                });
                match paid {
                    None => return,
                    Some(true) => return self.read_credit_again().await,
                    Some(false) => shown = Some(payment.clone()),
                }
            }
            if payment.state != WireState::Pending {
                return;
            }

            // Once the limit refused a read, a check doesn't hurry the next.
            let (wait, min_gap) = match limited {
                true => (Self::PAYMENT_LIMITED, Self::PAYMENT_LIMITED),
                false => (Self::PAYMENT_POLL, Self::PAYMENT_MIN_GAP),
            };
            self.wait_to_read(last_read, wait, min_gap, &mut checks)
                .await;
            let ready = self.read_account(|a| a.state.ready_payment(n));
            let Ok(Some((id, expires_at))) = ready else {
                return;
            };
            let grace = Self::PAYMENT_GRACE.as_millis() as u64;
            if self.platform.now_ms() > expires_at * 1000 + grace {
                self.update_account(|account| {
                    account.state.payment_ended(n, PaymentState::Expired);
                });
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
                Ok(read) => payment = read,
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
}
