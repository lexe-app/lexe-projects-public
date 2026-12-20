//! The iPhone app's purchases through Apple, which lexe.bot checks and
//! applies, each once.

use lexe_bot_core::api::{AppleTransactionsRequest, AppleTransactionsResponse};

use super::{Ctx, TaskError};
use crate::view::AppleOutcome;

impl Ctx {
    /// The most transactions a call carries. Each is a few KB, with
    /// Apple's certificates, so this keeps a call's body small.
    const APPLE_BATCH: usize = 10;

    /// Sends `transactions` as the unlocked account, a call per
    /// [`Self::APPLE_BATCH`], then reads the account again. Fails as a whole
    /// if a call fails, or answers for other than what it sent.
    pub(super) async fn apple_transactions(
        &self,
        transactions: Vec<String>,
    ) -> Result<Vec<AppleOutcome>, TaskError> {
        let token = self.token().await?;
        let mut outcomes = Vec::with_capacity(transactions.len());
        for batch in transactions.chunks(Self::APPLE_BATCH) {
            let request = AppleTransactionsRequest {
                transactions: batch.to_vec(),
            };
            let response = self
                .bot
                .post::<_, AppleTransactionsResponse>(
                    "/apple/transactions",
                    &request,
                    Some(&token),
                )
                .await?;
            if response.outcomes.len() != batch.len() {
                return Err(TaskError::other(
                    "lexe.bot answered for other purchases than were sent.",
                ));
            }
            outcomes
                .extend(response.outcomes.into_iter().map(AppleOutcome::from));
        }
        let _ = self.read_bot_account().await;
        Ok(outcomes)
    }
}
