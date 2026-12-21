//! Feedback, which lexe.bot keeps sealed for Lexe.

use lexe_bot_core::api::{BotErrorKind, FeedbackQuery, FeedbackResponse};

use super::{Ctx, TaskError};
use crate::{
    feedback::{self, Draft, Sealed},
    view::ErrorView,
};

impl Ctx {
    /// Seals `draft` to this environment's feedback key and sends it as the
    /// unlocked account. A failure the backend didn't explain says to try
    /// again.
    pub(super) async fn send_feedback(
        &self,
        draft: Draft,
    ) -> Result<(), ErrorView> {
        let software = self.config.software.clone();
        let key = self.config.environment.feedback_key();
        let sealed = draft.seal(&*self.platform, software, key).await?;
        let query = sealed.query;
        match self.put_feedback(sealed).await {
            Ok(FeedbackResponse { id }) => {
                tracing::info!(id, "Sent feedback");
                Ok(())
            }
            Err(e) => {
                tracing::warn!("Feedback not sent: {e:#}");
                Err(match e.bot_kind() {
                    Some(BotErrorKind::RateLimited) => e.view(),
                    Some(BotErrorKind::TooLong) => feedback::too_large(query),
                    _ => feedback::not_sent(),
                })
            }
        }
    }

    async fn put_feedback(
        &self,
        sealed: Sealed,
    ) -> Result<FeedbackResponse, TaskError> {
        let token = self.token().await?;
        let FeedbackQuery { pictures, chat } = sealed.query;
        let path = format!("/feedback?pictures={pictures}&chat={chat}");
        let timeout = Self::BLOB_TIMEOUT;
        let response = self
            .bot
            .put_bytes(&path, sealed.data, &token, timeout)
            .await?;
        Ok(response)
    }
}
