//! The relocks that a cloud home waits for. A device that turns the account's
//! lock on sends the home its signed record directly, as the server could
//! withhold it from the log. Until the log settles such a **relock**, the
//! home acts as locked. It keeps them on its computer beside its mark
//! ([`crate::mark`]), so that they wait through a sleep too.

use std::{collections::BTreeMap, path::Path, sync::Arc};

use lexe_bot_agent::computer::{Computer, ComputerError};
use lexe_bot_core::{
    ids::{HomeId, WriterId},
    log::{Privacy, PrivacyChange, Record, RecordRef, model::Model},
    session::Relock,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;

use crate::mark;

/// The relocks that wait, by what the home read of the log.
#[derive(Default)]
pub struct Relocks {
    kept: Kept,
    /// At most one of each device, its latest, in the order they arrived.
    waiting: Vec<(RecordRef, Relock)>,
    /// The `n` through which each device's relocks wait no more.
    settled: BTreeMap<WriterId, u64>,
}

/// What the home knows of the relocks it kept before it started.
#[derive(Copy, Clone, Default, Eq, PartialEq)]
pub enum Kept {
    #[default]
    Unread,
    Read,
    /// None of their files reads, so one that waits may be lost. The home
    /// acts as locked until the log turns the lock on again.
    Lost,
}

impl Relocks {
    /// Takes `relock`, if the account key signed it for the log that `model`
    /// reads, a device wrote it, and the log hasn't settled it. Returns
    /// whether that changed what waits.
    pub fn take(
        &mut self,
        relock: Relock,
        account_pk: &ed25519::PublicKey,
        model: &Model,
    ) -> bool {
        let Some(name) = self.opened(&relock, account_pk, model) else {
            return false;
        };
        let last = self.waiting.last().map(|(last, _)| *last);
        // A resent one counts as the last to arrive.
        self.waiting
            .retain(|(waiting, _)| waiting.writer != name.writer);
        self.waiting.push((name, relock));
        last != Some(name)
    }

    /// Takes the relocks `kept` on the computer, which arrived before those
    /// that wait already; `None` if their files don't read.
    pub fn take_kept(
        &mut self,
        kept: Option<Vec<Relock>>,
        account_pk: &ed25519::PublicKey,
        model: &Model,
    ) {
        let Some(kept) = kept else {
            self.kept = Kept::Lost;
            return;
        };
        self.kept = Kept::Read;
        let arrived = std::mem::take(&mut self.waiting);
        let arrived = arrived.into_iter().map(|(_, relock)| relock);
        for relock in kept.into_iter().chain(arrived) {
            self.take(relock, account_pk, model);
        }
    }

    /// Ends the waits that `record`, a `privacy` record that the log
    /// accepted, settles.
    pub fn settle(&mut self, record: &Record, edit: &Privacy) {
        self.settle_through(record.as_ref());
        // Another device ends the wait for a relock whose own device is
        // lost. Only an edit that locks may, as the lock must then be on by
        // the log.
        if let Privacy::V1 {
            after,
            change: PrivacyChange::TeeOnly(true),
        } = edit
        {
            if let Some(after) = after {
                self.settle_through(after.record);
            }
            if self.kept == Kept::Lost {
                self.kept = Kept::Read;
            }
        }
    }

    pub fn kept(&self) -> Kept {
        self.kept
    }

    /// The relocks that wait, in the order they arrived.
    pub fn waiting(&self) -> Vec<Relock> {
        let waiting = self.waiting.iter();
        waiting.map(|(_, relock)| relock.clone()).collect()
    }

    /// Whether the home acts as locked, whatever the log says: a relock
    /// waits, or one may be lost.
    pub fn locks(&self) -> bool {
        self.kept == Kept::Lost || !self.waiting.is_empty()
    }

    /// The name of the last to arrive of those that wait.
    pub fn last(&self) -> Option<RecordRef> {
        self.waiting.last().map(|(name, _)| *name)
    }

    /// The name of `relock`, if the home has to wait for it.
    fn opened(
        &self,
        relock: &Relock,
        account_pk: &ed25519::PublicKey,
        model: &Model,
    ) -> Option<RecordRef> {
        let name = relock.open(account_pk, model.epoch()?)?;
        let RecordRef { writer, n } = name;
        let by_home = HomeId::from_array(writer.to_array());
        let settled = self.settled.get(&writer).is_some_and(|last| n <= *last);
        let outdated = self
            .waiting
            .iter()
            .any(|(waiting, _)| waiting.writer == writer && n < waiting.n);
        let waits = model.home(&by_home).is_none() && !settled && !outdated;
        waits.then_some(name)
    }

    /// Ends the waits for the relocks that `writer` wrote through `n`.
    fn settle_through(&mut self, RecordRef { writer, n }: RecordRef) {
        let settled = self.settled.entry(writer).or_insert(n);
        *settled = n.max(*settled);
        let settled = *settled;
        self.waiting.retain(|(waiting, _)| {
            waiting.writer != writer || waiting.n > settled
        });
    }
}

/// The relocks that wait, on the home's computer, as a JSON array of each
/// one's base64. Two files hold the same, written in turn, so that a write
/// cut short leaves one whole. The account key's signature on each relock
/// stands in for the home's.
pub struct RelockFiles(Arc<dyn Computer>);

impl RelockFiles {
    /// The files, which relative paths put in [`mark::Marks::DIR`].
    pub const FILES: [&str; 2] = [".lexe-bot/relocks-0", ".lexe-bot/relocks-1"];

    pub fn new(computer: Arc<dyn Computer>) -> Self {
        Self(computer)
    }

    /// The relocks kept, once the computer answers: those of the first file
    /// that reads, which is the newer if they differ. `None` if there are
    /// files and none reads.
    pub async fn read(&self) -> Option<Vec<Relock>> {
        mark::until_read("the relocks", || self.read_files()).await
    }

    /// Keeps `relocks` in place of those kept before.
    pub async fn write(&self, relocks: &[Relock]) -> Result<(), ComputerError> {
        let json = serde_json::to_vec(relocks).expect("Relocks serialize");
        self.0.ready().await?;
        for file in Self::FILES {
            self.0.write(Path::new(file), &json).await?;
        }
        Ok(())
    }

    async fn read_files(&self) -> Result<Option<Vec<Relock>>, ComputerError> {
        self.0.ready().await?;
        let mut none_kept = true;
        for file in Self::FILES {
            let json = match self.0.read(Path::new(file), None).await {
                Ok(read) => read.data,
                Err(ComputerError::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            match serde_json::from_slice(&json) {
                Ok(relocks) => return Ok(Some(relocks)),
                Err(_) => tracing::warn!("The relocks at {file} don't read"),
            }
            none_kept = false;
        }
        Ok(none_kept.then(Vec::new))
    }
}
