//! The outbox as the device keeps it: each record of this device's that the
//! log doesn't have yet, stored as soon as it can be and whatever the sync's
//! state, so that it survives a restart before it is appended. Each is a
//! blob sealed under the log key, stored under its `n`, and an index lists
//! them, with the hashes of those the log took lately, the purges let go
//! that may land all the same, and the user's stops held for homes out of
//! reach. A record and the index that names it are stored as one, and only
//! then is it sent. The settings changed that no record holds yet are kept
//! with it, as one blob sealed the same, which the index says is there.

use std::time::Duration;

use futures_channel::{
    mpsc::{UnboundedReceiver, UnboundedSender},
    oneshot,
};
use futures_util::{
    StreamExt,
    future::{self, Either},
};
use lexe_bot_core::{
    ids::{BlobHash, ChatId},
    log::RecordRef,
    seal::LogKey,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    account::{
        self, AccountState, HeldStop, LetGo, Outgoing, SettingChange,
        SettingChanges,
    },
    remote::{Ctx, TaskError},
    view::{ErrorKind, ErrorView},
};

/// What the outbox's keeper is told.
pub(super) enum Keep {
    /// The outbox changed.
    Changed,
    /// Store what isn't, then answer.
    Flush(oneshot::Sender<()>),
}

/// The outbox's index, as the device keeps it.
#[derive(Default, Eq, PartialEq, Serialize, Deserialize)]
struct Index {
    /// The records', in order.
    ns: Vec<u64>,
    /// [`AccountState::recent`](crate::account::AccountState::recent).
    recent: Vec<(u64, [u8; 32])>,
    /// [`AccountState::let_go`](crate::account::AccountState::let_go): none
    /// in an index kept before purges.
    #[serde(default)]
    let_go: Vec<LetGo>,
    /// Held Stops. Read the old field name on upgrade. An older app
    /// skips the new field so it can't retry these unscoped.
    #[serde(default, alias = "stops", skip_serializing_if = "Vec::is_empty")]
    held_stops: Vec<(ChatId, RecordRef)>,
    /// Whether the device keeps
    /// [`AccountState::setting_changes`](crate::account::AccountState::setting_changes):
    /// not in an index kept before it did.
    #[serde(default)]
    settings: bool,
}

impl Ctx {
    const OUTBOX: &str = "outbox";
    /// Where the settings changed that no record holds yet are stored.
    const SETTINGS: &str = "outbox/settings";
    /// How soon a failed store is tried again, at first.
    const KEEP_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(50),
        false => Duration::from_secs(1),
    };

    /// Keeps the outbox as it changes, while the account is unlocked:
    /// `changed` says when it did, and `kept` tells the sync task once what
    /// it may send has, or the settings changed that it is to write.
    /// `stored` is what the device kept already.
    pub(super) async fn keep_outbox(
        &self,
        mut changed: UnboundedReceiver<Keep>,
        kept: UnboundedSender<()>,
    ) {
        let mut stored = match self.load_json::<Index>(Self::OUTBOX).await {
            Ok(stored) => stored.unwrap_or_default(),
            Err(e) => {
                self.error(e);
                Index::default()
            }
        };
        let mut flushes = Vec::<oneshot::Sender<()>>::new();
        // While stores fail, how long until the next try.
        let mut retry = None;
        loop {
            match self.keep_changes(&mut stored).await {
                Ok(()) => {
                    retry = None;
                    for flushed in flushes.drain(..) {
                        let _ = flushed.send(());
                    }
                    let _ = kept.unbounded_send(());
                }
                Err(TaskError::Stopped) => return,
                Err(e) => {
                    // Said once, while it keeps failing.
                    if retry.is_none() {
                        self.error(e);
                    }
                    let after =
                        retry.map_or(Self::KEEP_RETRY, |after| after * 2);
                    retry = Some(after.min(Self::MAX_BACKOFF));
                }
            }

            // Until a change, or the next try.
            let next = match retry {
                None => changed.next().await,
                Some(after) => {
                    let sleep = self.platform.sleep(after);
                    match future::select(changed.next(), sleep).await {
                        Either::Left((next, _)) => next,
                        Either::Right(((), _)) => continue,
                    }
                }
            };
            match next {
                Some(Keep::Changed) => (),
                Some(Keep::Flush(flushed)) => flushes.push(flushed),
                None => return,
            }
        }
    }

    /// Stores what was written since, the index that names it, and the
    /// deletion of what the log took, as one; then what was written may be
    /// sent.
    async fn keep_changes(&self, stored: &mut Index) -> Result<(), TaskError> {
        let keys = self.me.as_ref().ok_or(TaskError::Stopped)?.keys.clone();
        let (new, changes, index) = self.read_account(|account| {
            let state = &account.state;
            let outbox = state.outbox.iter();
            let new = outbox.filter(|mine| !mine.kept).cloned();
            let SettingChanges { changes, kept } = &state.setting_changes;
            let index = Index {
                ns: state.outbox.iter().map(|mine| mine.record.n).collect(),
                recent: state.recent.iter().copied().collect(),
                let_go: state.let_go.clone(),
                held_stops: state
                    .held_stops
                    .iter()
                    .map(|(&chat, held)| (chat, held.turn))
                    .collect(),
                settings: !changes.is_empty(),
            };
            let changes = (index.settings && !kept).then(|| changes.clone());
            (new.collect::<Vec<_>>(), changes, index)
        })?;
        if new.is_empty() && changes.is_none() && index == *stored {
            return Ok(());
        }

        let mut writes = Vec::with_capacity(new.len() + 2);
        for mine in &new {
            let blob = helpers::seal(&keys.log, mine)?;
            writes.push((helpers::key(mine.record.n), Some(blob)));
        }
        if let Some(changes) = &changes {
            let blob = helpers::seal(&keys.log, changes)?;
            writes.push((Self::SETTINGS.to_owned(), Some(blob)));
        } else if stored.settings && !index.settings {
            writes.push((Self::SETTINGS.to_owned(), None));
        }
        let json = serde_json::to_vec(&index).expect("Serializes");
        writes.push((Self::OUTBOX.to_owned(), Some(json)));
        let taken = stored.ns.iter().filter(|n| !index.ns.contains(n));
        writes.extend(taken.map(|n| (helpers::key(*n), None)));
        match self.write(|p| p.store_all(writes)).await {
            Ok(()) => *stored = index,
            Err(TaskError::Stopped) => return Err(TaskError::Stopped),
            Err(e) => {
                let message = match new.first() {
                    Some(mine) => {
                        let what = account::describe(&mine.record.body);
                        format!(
                            "Not sent, because this device couldn't save \
                             {what}: {e}"
                        )
                    }
                    None =>
                        format!("This device couldn't save the change: {e}"),
                };
                return Err(TaskError::Other(ErrorView::new(
                    ErrorKind::Other,
                    message,
                )));
            }
        }

        // A record rewritten meanwhile, as a purge planned again, waits to
        // be kept again, and so do settings changed again.
        self.update_account(|account| {
            let state = &mut account.state;
            let is_new = |mine: &&mut Outgoing| {
                new.iter().any(|new| new.sealed == mine.sealed)
            };
            for mine in state.outbox.iter_mut().filter(is_new) {
                mine.kept = true;
            }
            if changes.is_some_and(|kept| kept == state.setting_changes.changes)
            {
                state.setting_changes.kept = true;
            }
        });
        Ok(())
    }

    /// Deletes the outbox the device kept, as one, if it kept one: how many
    /// records it held.
    pub(super) async fn drop_outbox(&self) -> Result<usize, TaskError> {
        let Some(index) = self.load_json::<Index>(Self::OUTBOX).await? else {
            return Ok(0);
        };
        let records = index.ns.iter().map(|n| (helpers::key(*n), None));
        let settings = index.settings.then(|| Self::SETTINGS.to_owned());
        let rest = settings.into_iter().chain([Self::OUTBOX.to_owned()]);
        let deletes = records.chain(rest.map(|key| (key, None))).collect();
        self.write(|p| p.store_all(deletes)).await?;
        Ok(index.ns.len())
    }

    /// Puts the outbox the device kept in `state`, with the hashes of
    /// records of this device's the log took lately, the purges it let go
    /// and the settings changed that no record holds yet; or, if it can't
    /// read them, none of it.
    pub(super) async fn load_outbox(
        &self,
        log_key: &LogKey,
        state: &mut AccountState,
    ) -> Result<(), TaskError> {
        let index = self.load_json::<Index>(Self::OUTBOX).await?;
        let index = index.unwrap_or_default();
        let mut outbox = Vec::with_capacity(index.ns.len());
        for n in &index.ns {
            let key = helpers::key(*n);
            let mut mine = self.load_sealed::<Outgoing>(log_key, key).await?;
            mine.kept = true;
            outbox.push(mine);
        }
        let changes = match index.settings {
            true =>
                self.load_sealed(log_key, Self::SETTINGS.to_owned()).await?,
            false => Vec::<SettingChange>::new(),
        };
        state.outbox = outbox;
        state.setting_changes = SettingChanges {
            changes,
            kept: true,
        };
        state.recent = index.recent.into();
        state.let_go = index.let_go;
        // The old session may have sent the Stop before the app died.
        state.held_stops = index
            .held_stops
            .into_iter()
            .map(|(chat, turn)| {
                (
                    chat,
                    HeldStop {
                        turn,
                        may_send_unscoped: false,
                    },
                )
            })
            .collect();
        Ok(())
    }

    /// What the device stored under `key` as [`helpers::seal`] sealed it.
    async fn load_sealed<T: DeserializeOwned>(
        &self,
        log_key: &LogKey,
        key: String,
    ) -> Result<T, TaskError> {
        let storage =
            |e: &dyn std::fmt::Display| TaskError::storage(e.to_string());
        let value = self.platform.load(key).await?;
        let value =
            value.ok_or_else(|| storage(&"A saved change is missing"))?;
        let (hash, sealed) = value
            .split_first_chunk::<32>()
            .ok_or_else(|| storage(&"A saved change is cut short"))?;
        let json = log_key
            .open_blob(&BlobHash::from_array(*hash), sealed)
            .map_err(|e| storage(&e))?;
        serde_json::from_slice(&json).map_err(|e| storage(&e))
    }
}

mod helpers {
    use super::*;

    /// Where the outbox's record `n` is stored.
    pub(super) fn key(n: u64) -> String {
        format!("outbox/{n}")
    }

    /// `value`, as it is stored: its blob's hash, then the blob.
    pub(super) fn seal(
        log_key: &LogKey,
        value: &impl Serialize,
    ) -> Result<Vec<u8>, TaskError> {
        let json = serde_json::to_vec(value).expect("Serializes");
        let sealed = log_key
            .seal_blob(&mut SysRng::new(), &json)
            .map_err(|e| TaskError::storage(e.to_string()))?;
        Ok([sealed.hash.as_slice(), &sealed.data].concat())
    }
}
