//! The files attached to messages: each sealed into a blob under the log
//! key and uploaded before the message that carries it is sent, and
//! downloaded and opened again for the user.

use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use lexe_bot_core::{api::BotErrorKind, ids::BlobHash, seal::MAX_BLOB_LEN};
use lexe_crypto::rng::SysRng;

use super::{Ctx, TaskError};
use crate::{
    client::{Answer, File},
    view::{AttachmentView, ErrorKind, ErrorView},
};

impl Ctx {
    /// How long a blob's upload or download may take: 32 MiB at about half
    /// a megabit a second.
    const BLOB_TIMEOUT: Duration = Duration::from_secs(10 * 60);

    /// Uploads each of `files` in turn, and answers for it. lexe.bot takes
    /// two uploads of an account's at once and refuses a third, so one at a
    /// time leaves room for another device's, and a slow line goes no
    /// faster with two.
    pub(super) async fn upload_each(
        &self,
        mut files: UnboundedReceiver<(File, Answer<AttachmentView>)>,
    ) {
        while let Some((file, answer)) = files.next().await {
            let uploaded = self.upload(file).await;
            let _ = answer.send(uploaded.map_err(|e| e.blob_view()));
        }
    }

    /// Seals `file` into a blob, off the task where the platform can, and
    /// uploads it: what a message needs to carry it.
    async fn upload(&self, file: File) -> Result<AttachmentView, TaskError> {
        let me = self.me.clone().ok_or(TaskError::Stopped)?;
        let File {
            name,
            media_type,
            data,
        } = file;
        let size = data.len() as u64;
        let seal = move || me.keys.log.seal_blob(&mut SysRng::new(), &data);
        let sealed = self
            .blocking(seal)
            .await?
            .map_err(|_| TaskError::Other(ErrorView::too_large(&name)))?;
        let token = self.token().await?;
        let path = format!("/blob/{}", sealed.hash);
        let timeout = Self::BLOB_TIMEOUT;
        self.bot
            .put_bytes(&path, sealed.data, &token, timeout)
            .await?;
        Ok(AttachmentView {
            hash: sealed.hash.to_string(),
            name: Some(name),
            media_type,
            size,
        })
    }

    /// Downloads blob `hash` and opens it, off the task where the platform
    /// can.
    pub(super) async fn download(
        &self,
        hash: BlobHash,
    ) -> Result<Vec<u8>, TaskError> {
        let me = self.me.clone().ok_or(TaskError::Stopped)?;
        let token = self.token().await?;
        let path = format!("/blob/{hash}");
        let timeout = Self::BLOB_TIMEOUT;
        let sealed = self
            .bot
            .get_bytes(&path, &token, MAX_BLOB_LEN, timeout)
            .await?;
        let open = move || me.keys.log.open_blob(&hash, &sealed);
        self.blocking(open).await?.map_err(|e| {
            let message = format!("The file can't be opened: {e}");
            TaskError::Other(ErrorView::new(ErrorKind::Other, message))
        })
    }
}

impl TaskError {
    /// What to tell the user of a file's upload or download.
    pub(super) fn blob_view(&self) -> ErrorView {
        match self {
            Self::Api(e)
                if e.bot_kind() == Some(BotErrorKind::QuotaExceeded) =>
                ErrorView::storage_full(),
            _ => self.view(),
        }
    }
}
