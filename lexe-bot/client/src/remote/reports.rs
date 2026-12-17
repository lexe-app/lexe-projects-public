//! Reports of replies, which lexe.bot mails to Lexe's support.

use lexe_bot_core::api::{Empty, ReportRequest};

use super::{Ctx, TaskError};

impl Ctx {
    /// Sends `report` as the unlocked account.
    pub(super) async fn report(
        &self,
        report: ReportRequest,
    ) -> Result<(), TaskError> {
        let token = self.token().await?;
        self.bot
            .post::<_, Empty>("/report", &report, Some(&token))
            .await?;
        Ok(())
    }
}
