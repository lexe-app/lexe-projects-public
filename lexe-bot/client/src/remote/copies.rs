//! The copies of homes' files as the device keeps them, each sealed under
//! the account's copy key. One task does what the account's state asks of
//! them, in order, so that the store follows the state.

use std::sync::Arc;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::{
    StreamExt,
    future::{self, Either},
};
use lexe_bot_core::{
    copy::{CopyKey, CopyPart},
    ids::CopyId,
};
use lexe_crypto::rng::SysRng;

use super::{Ctx, TaskError};
use crate::{
    copies::{Copies, CopyHead, CopyJob, FileCache, MATCHED_EVERY},
    keys::Keys,
    platform::SealedCopy,
};

impl Ctx {
    /// This device's [`FileCache`], as JSON: absent while never chosen.
    pub(super) const FILE_CACHE: &str = "file-cache";

    /// The copies that the device keeps for the account of `keys`. Those it
    /// can't read go, and while the store fails, there are none.
    pub(super) async fn kept_copies(&self, keys: &Keys) -> Copies {
        let cache = self.load_json::<FileCache>(Self::FILE_CACHE).await;
        let cache = cache.ok().flatten().unwrap_or_default();
        let sealed = self.platform.copy_heads().await.unwrap_or_else(|e| {
            tracing::warn!("Couldn't read the copies of files: {e}");
            Vec::new()
        });
        let (mut heads, mut gone) = (Vec::new(), Vec::new());
        for (id, sealed) in sealed {
            let head = keys.copies.open(&id, CopyPart::Head, &sealed).ok();
            match head.and_then(|head| serde_json::from_slice(&head).ok()) {
                Some(head) => heads.push((id, head)),
                None => gone.push(id),
            }
        }
        let (copies, excess) = Copies::new(cache, heads);
        gone.extend(excess);
        if !gone.is_empty()
            && let Err(e) = self.write(|p| p.remove_copies(gone)).await
        {
            tracing::warn!("Couldn't remove copies of files: {e}");
        }
        copies
    }

    /// Does each of `jobs` in turn, while the account is unlocked, and keeps
    /// when the copies last matched every [`MATCHED_EVERY`].
    pub(super) async fn keep_copies(
        &self,
        mut jobs: UnboundedReceiver<CopyJob>,
    ) {
        loop {
            let tick = self.platform.sleep(MATCHED_EVERY);
            let job = match future::select(jobs.next(), tick).await {
                Either::Left((Some(job), _)) => job,
                Either::Left((None, _)) => return,
                Either::Right(_) => {
                    let now = self.platform.now_ms();
                    self.update_account(|a| a.state.copies_matched(now));
                    continue;
                }
            };
            match self.do_copy_job(job).await {
                Ok(()) => (),
                Err(TaskError::Stopped) => return,
                // The user loses nothing but a copy.
                Err(e) => tracing::warn!("The copies of files: {e}"),
            }
        }
    }

    async fn do_copy_job(&self, job: CopyJob) -> Result<(), TaskError> {
        let keys = self.me.as_ref().ok_or(TaskError::Stopped)?.keys.clone();
        match job {
            CopyJob::Keep(copies) => {
                let ids = copies.iter().map(|(id, ..)| *id);
                let ids = ids.collect::<Vec<_>>();
                let seal = move || {
                    let sealed = copies.into_iter().map(|(id, head, body)| {
                        helpers::seal(&keys.copies, id, &head, body)
                    });
                    sealed.collect::<Vec<_>>()
                };
                let sealed = self.blocking(seal).await?;
                let kept = self.write(|p| p.store_copies(sealed)).await;
                if kept.is_err() {
                    self.update_account(|a| a.state.copies_not_kept(&ids));
                }
                kept
            }
            CopyJob::Remove(ids) => self.write(|p| p.remove_copies(ids)).await,
            CopyJob::Load(id, generation) => {
                let body = self.load_body(keys, id).await;
                let body = body.unwrap_or_else(|e| {
                    tracing::warn!("Couldn't read a copy of a file: {e}");
                    None
                });
                self.update_account(|a| {
                    a.state.copy_loaded(id, generation, body)
                });
                Ok(())
            }
        }
    }

    /// The body of copy `id`, if it is kept and opens.
    async fn load_body(
        &self,
        keys: Arc<Keys>,
        id: CopyId,
    ) -> Result<Option<Vec<u8>>, TaskError> {
        let Some(sealed) = self.platform.copy_body(id).await? else {
            return Ok(None);
        };
        let open = move || keys.copies.open(&id, CopyPart::Body, &sealed);
        Ok(self.blocking(open).await?.ok())
    }
}

mod helpers {
    use super::*;

    pub(super) fn seal(
        key: &CopyKey,
        id: CopyId,
        head: &CopyHead,
        body: Option<Vec<u8>>,
    ) -> SealedCopy {
        let seal = |part, data: &[u8]| {
            let sealed = key.seal(&mut SysRng::new(), &id, part, data);
            sealed.expect("A copy is at most MAX_COPY_LEN")
        };
        let head = serde_json::to_vec(head).expect("Heads serialize");
        SealedCopy {
            id,
            head: seal(CopyPart::Head, &head),
            body: body.map(|body| seal(CopyPart::Body, &body)),
        }
    }
}
