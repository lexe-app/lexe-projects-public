//! The outbox as the device keeps it: each record of this device's that the
//! log doesn't have yet, stored as soon as it is written and whatever the
//! sync's state, so that it survives a restart before it is appended. Each
//! is a blob sealed under the log key, stored under its `n`, and an index
//! lists them. Only what is stored is sent.

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures_util::StreamExt;
use lexe_bot_core::{ids::BlobHash, seal::LogKey};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;

use crate::{
    account::{self, Outgoing},
    remote::{Ctx, TaskError},
    view::{ErrorKind, ErrorView},
};

impl Ctx {
    /// The index of the stored outbox: the records' `n`s, in order.
    const OUTBOX: &str = "outbox";

    /// Keeps the outbox as it changes, while the account is unlocked:
    /// `changed` says when it did, and `kept` tells the sync task once what
    /// it may send has. `stored` is what the device kept already.
    pub(super) async fn keep_outbox(
        &self,
        mut changed: UnboundedReceiver<()>,
        kept: UnboundedSender<()>,
    ) {
        let mut stored = match self.load_index().await {
            Ok(stored) => stored,
            Err(e) => {
                self.error(e);
                Vec::new()
            }
        };
        loop {
            if let Err(e) = self.keep_changes(&mut stored).await {
                self.error(e);
            }
            let _ = kept.unbounded_send(());
            if changed.next().await.is_none() {
                return;
            }
        }
    }

    /// Stores what was written since, then the index, then deletes what the
    /// log took, so that the index never names a record that isn't there.
    async fn keep_changes(
        &self,
        stored: &mut Vec<u64>,
    ) -> Result<(), TaskError> {
        let keys = self.me.as_ref().ok_or(TaskError::Stopped)?.keys.clone();
        let log_key = &keys.log;
        let new = self.read_account(|account| {
            let outbox = account.state.outbox.iter();
            outbox
                .filter(|mine| !mine.kept)
                .cloned()
                .collect::<Vec<_>>()
        })?;
        for mine in new {
            let n = mine.record.n;
            if let Err(e) = self.store_outgoing(log_key, &mine).await {
                // What came after it goes too, or this device's count would
                // skip.
                self.update_account(|account| {
                    let outbox = &mut account.state.outbox;
                    outbox.retain(|mine| mine.kept || mine.record.n < n);
                    let what = account::describe(&mine.record.body);
                    let message =
                        format!("Not saved, so not sent: {what}: {e}");
                    account
                        .state
                        .errors
                        .push(ErrorView::new(ErrorKind::Other, message));
                });
                break;
            }
            self.update_account(|account| {
                let outbox = account.state.outbox.iter_mut();
                if let Some(mine) = outbox.into_iter().find(|m| m.record.n == n)
                {
                    mine.kept = true;
                }
            });
        }

        let index = self.read_account(|account| {
            let outbox = account.state.outbox.iter();
            outbox.map(|mine| mine.record.n).collect::<Vec<_>>()
        })?;
        if index == *stored {
            return Ok(());
        }
        let json = serde_json::to_vec(&index).expect("Serializes");
        self.platform.store(Self::OUTBOX.into(), Some(json)).await?;
        // A record the index doesn't name is never read, so one that stays
        // only takes space.
        for n in stored.iter().filter(|n| !index.contains(n)) {
            let _ = self.platform.store(helpers::key(*n), None).await;
        }
        *stored = index;
        Ok(())
    }

    /// Stores `mine`: its blob's hash, then the blob.
    async fn store_outgoing(
        &self,
        log_key: &LogKey,
        mine: &Outgoing,
    ) -> Result<(), TaskError> {
        let json = serde_json::to_vec(mine).expect("Serializes");
        let sealed = log_key
            .seal_blob(&mut SysRng::new(), &json)
            .map_err(|e| TaskError::storage(e.to_string()))?;
        let value = [sealed.hash.as_slice(), &sealed.data].concat();
        let key = helpers::key(mine.record.n);
        self.platform.store(key, Some(value)).await?;
        Ok(())
    }

    /// The `n`s of the outbox the device kept.
    async fn load_index(&self) -> Result<Vec<u64>, TaskError> {
        let Some(index) = self.platform.load(Self::OUTBOX.into()).await? else {
            return Ok(Vec::new());
        };
        serde_json::from_slice::<Vec<u64>>(&index)
            .map_err(|e| TaskError::storage(e.to_string()))
    }

    /// The outbox the device kept.
    pub(super) async fn load_outbox(
        &self,
        log_key: &LogKey,
    ) -> Result<Vec<Outgoing>, TaskError> {
        let storage =
            |e: &dyn std::fmt::Display| TaskError::storage(e.to_string());
        let index = self.load_index().await?;
        let mut outbox = Vec::with_capacity(index.len());
        for n in &index {
            let value = self.platform.load(helpers::key(*n)).await?;
            let value = value.ok_or_else(|| storage(&"A record is missing"))?;
            let (hash, sealed) = value
                .split_first_chunk::<32>()
                .ok_or_else(|| storage(&"Truncated"))?;
            let json = log_key
                .open_blob(&BlobHash::from_array(*hash), sealed)
                .map_err(|e| storage(&e))?;
            let mut mine = serde_json::from_slice::<Outgoing>(&json)
                .map_err(|e| storage(&e))?;
            mine.kept = true;
            outbox.push(mine);
        }
        Ok(outbox)
    }
}

mod helpers {
    /// Where the outbox's record `n` is stored.
    pub(super) fn key(n: u64) -> String {
        format!("outbox/{n}")
    }
}
