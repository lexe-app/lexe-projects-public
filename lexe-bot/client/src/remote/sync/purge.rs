//! Erasing deleted chats: the purges this device sends, and the husks it
//! takes for the purges it reads.
//!
//! While the sync is live, lexe.bot erases, and the model owes something
//! ([`Model::owed`]), the device plans a purge once the log has stood still
//! a while ([`Ctx::PURGE_QUIET`]). It husks as many of the records owed as a
//! purge takes: those the replica holds whole, and those it keeps only by
//! hash, which it fetches. The `purge` record that names them is numbered
//! and kept in the outbox like any record of this device's, and those
//! written after it wait behind it. It goes by itself, with its husks, in
//! one `POST /v1/log/purge`, and once lexe.bot takes it the device puts the
//! husks in place of the entries it holds whole. A memory's entries are owed
//! only while lexe.bot says that it erases them too
//! ([`AccountState::erases_entries`]).
//!
//! A record owed that this release can't husk, such as one whose husk would
//! be too long, is set aside until the account is next unlocked, with a
//! warning, and the device plans without it and the files it refers to
//! ([`AccountState::aside`]).
//!
//! - 409 `LogMoved`: the log grew since the device read it. The device reads
//!   on, then plans again, in the purge's place.
//! - No answer: the purge may have landed. The device connects again and,
//!   unless its read finds the purge, sends it again as it was.
//! - 429 `RateLimited`, as devices erasing at once may pass lexe.bot's limit:
//!   no purge goes for a while ([`Ctx::PURGE_LIMITED`]), then the outbox's
//!   purge goes again, if all it names is still owed.
//! - Any other refusal, such as 404 `NotEnabled`: no purge goes until the next
//!   connection, and nothing shows.
//!
//! A record written while the outbox's purge can't go doesn't wait behind
//! it: a purge that names nothing takes the purge's place under its `n`,
//! and goes as records do.
//!
//! A purge sent `after` the log's last entry lands, if at all, as the next.
//! So the device puts another purge in its place only once the replica
//! holds another entry there, or once a purge it read erased a record that
//! it names, which lexe.bot then refuses. One let go after a refusal may
//! still land, from a send that went unanswered: the device remembers it
//! until the replica holds the entry after, and should it land, takes it
//! as landed ([`AccountState::let_go`]).
//!
//! A purge, this device's or another's, names entries that the replica may
//! hold whole. The device fetches each from the server, and puts it in place
//! only if it is the husk of what the replica holds ([`erase::replaces`]):
//! anything else refuses the log. What is left to fetch is found again at
//! each start: a number a purge names whose entry is no husk.
//!
//! [`AccountState::aside`]: crate::account::AccountState::aside
//! [`AccountState::erases_entries`]: crate::account::AccountState::erases_entries
//! [`AccountState::let_go`]: crate::account::AccountState::let_go
//! [`Model::owed`]: lexe_bot_core::log::model::Model::owed

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use lexe_bot_core::{
    api::{
        BotErrorKind, LogEntry, PurgeRequest, PurgeResponse, ReadResponse,
        SealedHusk, SealedRecord,
    },
    log::{Body, erase},
};
use lexe_crypto::rng::SysRng;

use super::{Ended, Sync, helpers};
use crate::{
    keys::Keys,
    platform::{Kept, KeptData},
    remote::{Ctx, TaskError},
};

/// What a connection does about erasing.
pub(super) struct Erasing {
    /// When to plan a purge, in unix milliseconds: once the log has stood
    /// still a while.
    pub plan_at: Option<u64>,
    /// Whether to send the outbox's purge once it is kept: as the connection
    /// starts, once planned, or once a rate limit's wait ends.
    send: bool,
    /// The outbox's purge as planned, if it was this connection.
    planned: Option<Planned>,
    /// The `after` with which lexe.bot refused the outbox's purge as the log
    /// had moved: once the replica holds the entry after it, the purge can't
    /// land, and is planned again.
    moved: Option<u64>,
    /// Whether lexe.bot refused a purge as one it doesn't take now.
    stopped: bool,
    /// Until when no purge goes, in unix milliseconds, as lexe.bot refused
    /// one as too many.
    limited: Option<u64>,
}

/// A purge, by its `n`, and the entries it names: as the replica holds them,
/// and their husks, sealed.
struct Planned {
    n: u64,
    held: Vec<Kept>,
    husks: Vec<SealedHusk>,
}

/// Why a purge's husks weren't made.
enum Unmade {
    /// The server's log doesn't hold what the replica does.
    Differs,
    /// An entry kept by hash is a husk on the server already, by a purge the
    /// device hasn't read yet.
    Erased,
    /// This release can't husk records that its model owes: each, by its
    /// number, with why.
    Faults(Vec<(u64, &'static str)>),
}

impl Erasing {
    pub fn new() -> Self {
        Self {
            plan_at: None,
            send: true,
            planned: None,
            moved: None,
            stopped: false,
            limited: None,
        }
    }
}

impl Ctx {
    /// About how long the log stands still before a purge is planned: a
    /// random wait from half of it to all of it. A delete's follow-ups land
    /// first, and of two devices live at once, the later finds the earlier's
    /// purge and owes nothing. One that loses the race anyway is refused with
    /// `LogMoved`, and lets its purge go once it reads the other's.
    const PURGE_QUIET: Duration = match cfg!(test) {
        true => Duration::from_millis(200),
        false => Duration::from_secs(10),
    };
    /// About how long no purge goes once lexe.bot refused one as too many:
    /// a random wait from half of it to all of it.
    const PURGE_LIMITED: Duration = Duration::from_secs(120);

    /// Has the connection plan a purge once the log stands still, if
    /// lexe.bot erases, but not before a rate limit's wait ends.
    pub(super) fn arm_purge(&self, erasing: &mut Erasing) {
        let erases = self.read_account(|account| account.state.erases);
        if erases.unwrap_or(false) && !erasing.stopped {
            let quiet = Self::jittered(Self::PURGE_QUIET).as_millis() as u64;
            let at = self.platform.now_ms() + quiet;
            erasing.plan_at = Some(at.max(erasing.limited.unwrap_or(0)));
        }
    }

    /// Plans a purge, as the log stood still: in the outbox's purge's place
    /// once that can't land, or a new one if the outbox is empty. Each send
    /// of the outbox's purge went `after` the replica's last entry then,
    /// which only grows, so once the replica holds the entry after the one
    /// refused as moved, no send of it can land. Once a rate limit's wait
    /// ends, the outbox's purge goes again, as at the next connection.
    pub(super) async fn plan_purge(
        &self,
        sync: &Sync,
        erasing: &mut Erasing,
    ) -> Result<Option<Ended>, TaskError> {
        // Planning waits out a rate limit (`arm_purge`), so any wait is over.
        if erasing.limited.take().is_some() {
            erasing.send = true;
        }
        let moved = erasing.moved.is_some_and(|after| sync.replica > after);
        let again = self.read_account(|account| {
            let state = &account.state;
            match state.outbox_purge() {
                Some(_) => moved.then_some(true),
                None => state.outbox.is_empty().then_some(false),
            }
        })?;
        match again {
            Some(again) => self.plan(sync, erasing, again).await,
            None => Ok(None),
        }
    }

    /// Sends the outbox's purge with its husks, if it is kept and due. One
    /// that names a record no longer owed, as another's purge erased it,
    /// can't land, so it is planned again: each earlier send of it passed
    /// this check, so the replica has grown past the entry each went
    /// `after`, and none can land.
    pub(super) async fn send_purge(
        &self,
        sync: &mut Sync,
        erasing: &mut Erasing,
    ) -> Result<Option<Ended>, TaskError> {
        let first = self.read_account(|account| {
            let state = &account.state;
            let purge = state.outbox_purge()?;
            let unsent = purge.record.n >= sync.sent;
            let behind = state.outbox.len() > 1;
            unsent.then(|| (purge.clone(), behind, state.erases))
        })?;
        let Some((purge, behind, erases)) = first else {
            return Ok(None);
        };
        if erasing.stopped || erasing.limited.is_some() || !erases {
            // A record behind it can't wait that long.
            if behind {
                self.let_go_purge(sync);
            }
            return Ok(None);
        }
        if !erasing.send || !purge.kept {
            return Ok(None);
        }
        erasing.send = false;

        let Body::Purge { seqs, blobs } = purge.record.body else {
            return Ok(None);
        };
        let seqs = named(&seqs);
        let stale = self.read_account(|account| {
            let owed = account.state.owed();
            !seqs.iter().all(|seq| owed.seqs().contains(seq))
        })?;
        if stale {
            return self.plan(sync, erasing, true).await;
        }
        let n = purge.record.n;
        let Planned { held, husks, .. } = match erasing.planned.take() {
            Some(planned) if planned.n == n => planned,
            _ => match self.make_husks(sync, seqs).await? {
                Ok((held, husks)) => Planned { n, held, husks },
                // It names what is set aside now.
                Err(Unmade::Faults(faults)) => {
                    self.set_aside(faults);
                    return self.plan(sync, erasing, true).await;
                }
                Err(unmade) => return Ok(self.unmade(unmade, sync, erasing)),
            },
        };

        let epoch = self.read_account(|account| account.state.model.epoch())?;
        let after = sync.replica;
        let request = PurgeRequest {
            epoch: epoch.ok_or(TaskError::Stopped)?,
            after,
            purge: SealedRecord(purge.sealed),
            husks,
            blobs,
        };
        let token = self.token().await?;
        let sent = self
            .bot
            .post::<_, PurgeResponse>("/log/purge", &request, Some(&token))
            .await
            .inspect_err(|e| self.forget_refused(&token, e));
        let e = match sent {
            Ok(_) => {
                sync.sent = n + 1;
                let husks = request.husks.into_iter().map(|husk| husk.data.0);
                let seqs = self.put_husks(held, husks.collect()).await?;
                self.update_account(|account| {
                    account.state.husks.extend(seqs);
                });
                return Ok(None);
            }
            Err(e) => e,
        };
        match e.bot_kind() {
            Some(BotErrorKind::LogMoved) => erasing.moved = Some(after),
            Some(BotErrorKind::RateLimited) => {
                let wait = Self::jittered(Self::PURGE_LIMITED);
                let until = self.platform.now_ms() + wait.as_millis() as u64;
                erasing.limited = Some(until);
                erasing.plan_at = Some(until);
            }
            Some(BotErrorKind::WrongEpoch) => return Ok(Some(Ended::Stopped)),
            Some(
                BotErrorKind::Unauthorized
                | BotErrorKind::AccountDeleted
                | BotErrorKind::AccountReset
                | BotErrorKind::UpdateRequired,
            ) => return Err(e.into()),
            _ if e.unanswered() =>
                return Ok(Some(Ended::Closed { useful: false })),
            kind => {
                // Its words may name the log's numbers, so not them.
                if kind != Some(BotErrorKind::NotEnabled) {
                    let code = e.code();
                    tracing::warn!(?kind, code, "lexe.bot refused a purge");
                }
                erasing.stopped = true;
                erasing.plan_at = None;
            }
        }
        Ok(None)
    }

    /// Fetches the husks of the entries that a purge named while the
    /// replica held them whole, and puts each in place once it checks that
    /// it stands for that entry. A refused log if one doesn't.
    pub(super) async fn fetch_husks(
        &self,
        sync: &Sync,
    ) -> Result<Option<Ended>, TaskError> {
        loop {
            // A run at a time, as a read of the log gives one.
            let run = self.read_account(|account| {
                first_run(&account.state.unfetched, Self::READ_PAGE.into())
            })?;
            let Some((first, count)) = run else {
                return Ok(None);
            };
            // One kept by hash stays, as its husk's hash is the same.
            let seqs = (first..first + count).collect();
            let mut held = self.load_entries(seqs).await?;
            held.retain(|kept| matches!(kept.data, KeptData::Signed(_)));
            let seqs = held.iter().map(|kept| kept.seq).collect();
            let Some(mut fetched) = self.fetch_entries(seqs).await? else {
                return Ok(Some(Ended::Refused(helpers::refused(
                    Self::DIFFERS,
                ))));
            };

            let mut husks = Vec::with_capacity(held.len());
            let mut each = held.iter();
            self.in_slices(|| {
                self.slice(&mut each, |kept| {
                    let entry = fetched.remove(&kept.seq);
                    husks.extend(entry.and_then(|e| sync.husk_of(kept, e)));
                })
            })
            .await;
            if husks.len() < held.len() {
                return Ok(Some(Ended::Refused(helpers::refused(
                    Self::DIFFERS,
                ))));
            }
            if !held.is_empty() {
                self.put_husks(held, husks).await?;
            }
            self.update_account(|account| {
                let unfetched = &mut account.state.unfetched;
                unfetched.retain(|seq| !(first..first + count).contains(seq));
            });
        }
    }

    /// Plans a purge of what is owed, as many records as one takes, in the
    /// outbox's purge's place if `again`. With nothing owed, the outbox's
    /// purge goes. Records it can't husk are set aside, and it plans again
    /// without them.
    async fn plan(
        &self,
        sync: &Sync,
        erasing: &mut Erasing,
        again: bool,
    ) -> Result<Option<Ended>, TaskError> {
        let (batch, held, husks) = loop {
            let batch =
                self.read_account(|account| account.state.owed().batch())?;
            if batch.is_empty() {
                if again {
                    self.let_go_purge(sync);
                }
                return Ok(None);
            }
            let seqs = batch.seqs().iter().copied().collect();
            match self.make_husks(sync, seqs).await? {
                Ok((held, husks)) => break (batch, held, husks),
                Err(Unmade::Faults(faults)) => self.set_aside(faults),
                Err(unmade) => return Ok(self.unmade(unmade, sync, erasing)),
            }
        };

        let now = self.platform.now_ms();
        let written = self.update_account(|account| {
            let (state, keys) = (&mut account.state, &account.keys);
            match again {
                true => Some(state.rewrite_purge(now, batch.purge(), keys)),
                // A record written meanwhile goes first.
                false if !state.outbox.is_empty() => None,
                false => Some(state.write(now, batch.purge(), keys)),
            }
        });
        match written.ok_or(TaskError::Stopped)? {
            Some(Ok(purge)) => {
                erasing.planned = Some(Planned {
                    n: purge.n,
                    held,
                    husks,
                });
                erasing.send = true;
                erasing.moved = None;
                self.outbox_changed();
            }
            Some(Err(e)) => {
                let message = e.message;
                tracing::warn!("Can't erase: {message}");
                erasing.stopped = true;
            }
            None => self.arm_purge(erasing),
        }
        Ok(None)
    }

    /// Lets go of the outbox's purge, which lexe.bot didn't take, though an
    /// earlier send of it may land all the same: one that names nothing
    /// takes its place, and goes as records do.
    fn let_go_purge(&self, sync: &Sync) {
        let now = self.platform.now_ms();
        let changed = self.update_account(|account| {
            let state = &mut account.state;
            state.let_go_purge(now, sync.replica, &account.keys)
        });
        if changed == Some(true) {
            self.outbox_changed();
        }
    }

    /// What a purge whose husks weren't made comes to.
    fn unmade(
        &self,
        unmade: Unmade,
        sync: &Sync,
        erasing: &mut Erasing,
    ) -> Option<Ended> {
        match unmade {
            Unmade::Differs =>
                return Some(Ended::Refused(helpers::refused(Self::DIFFERS))),
            // The purge that erased it is on its way.
            Unmade::Erased => erasing.moved = Some(sync.replica),
            Unmade::Faults(_) => unreachable!("Set aside, then planned again"),
        }
        None
    }

    /// Sets aside the owed records that this release can't husk, each with
    /// why, until the account is next unlocked: as none is husked again,
    /// each is warned of once.
    fn set_aside(&self, faults: Vec<(u64, &'static str)>) {
        for (_, why) in &faults {
            tracing::warn!("Can't erase: {why}");
        }
        self.update_account(|account| {
            let seqs = faults.iter().map(|(seq, _)| *seq);
            account.state.aside.extend(seqs);
        });
    }

    /// The replica's entries at `seqs`, ascending, and the husk of each,
    /// sealed: of what the replica holds, or of the server's entry, for one
    /// it keeps only by hash. Or else each that this release can't husk.
    async fn make_husks(
        &self,
        sync: &Sync,
        seqs: Vec<u64>,
    ) -> Result<Result<(Vec<Kept>, Vec<SealedHusk>), Unmade>, TaskError> {
        let held = self.load_entries(seqs).await?;
        let by_hash = held
            .iter()
            .filter(|kept| !matches!(kept.data, KeptData::Signed(_)));
        let by_hash = by_hash.map(|kept| kept.seq).collect();
        let Some(fetched) = self.fetch_entries(by_hash).await? else {
            return Ok(Err(Unmade::Differs));
        };

        let keys = self.read_account(|account| account.keys.clone())?;
        let mut husks = Vec::with_capacity(held.len());
        let (mut faults, mut unmade) = (Vec::new(), None);
        let mut each = held.iter();
        self.in_slices(|| {
            self.slice(&mut each, |kept| {
                if unmade.is_none() {
                    match sync.husk(&keys, kept, &fetched) {
                        Ok(husk) => husks.push(husk),
                        Err(Unmade::Faults(more)) => faults.extend(more),
                        Err(e) => unmade = Some(e),
                    }
                }
            })
        })
        .await;
        Ok(match unmade {
            Some(unmade) => Err(unmade),
            None if !faults.is_empty() => Err(Unmade::Faults(faults)),
            None => Ok((held, husks)),
        })
    }

    /// Puts `husks` in place of the entries of `held` that the replica holds
    /// whole, in the same order; returns their numbers.
    async fn put_husks(
        &self,
        held: Vec<Kept>,
        husks: Vec<Vec<u8>>,
    ) -> Result<Vec<u64>, TaskError> {
        let (mut freed, mut taken) = (0, 0);
        let entries = held.into_iter().zip(husks).filter_map(|(kept, husk)| {
            // One kept by hash keeps it, as its husk's hash is the same.
            let KeptData::Signed(sealed) = kept.data else {
                return None;
            };
            freed += sealed.len() as u64;
            taken += husk.len() as u64;
            Some(Kept {
                seq: kept.seq,
                at: kept.at,
                data: KeptData::Signed(husk),
            })
        });
        let entries = entries.collect::<Vec<_>>();
        let seqs = entries.iter().map(|kept| kept.seq).collect();
        self.write(|p| p.replace_log(entries)).await?;
        self.update_account(|account| {
            let bytes = &mut account.state.replica_bytes;
            *bytes = (*bytes + taken).saturating_sub(freed);
        });
        Ok(seqs)
    }

    /// The replica's entries at `seqs`, ascending, each of which it holds.
    async fn load_entries(
        &self,
        seqs: Vec<u64>,
    ) -> Result<Vec<Kept>, TaskError> {
        let mut entries = Vec::with_capacity(seqs.len());
        for (first, count) in runs(&seqs) {
            let (mut next, end) = (first, first + count);
            while next < end {
                let limit = u32::try_from(end - next).unwrap_or(u32::MAX);
                let page = self.platform.load_log(
                    next - 1,
                    limit,
                    Self::REPLICA_PAGE_BYTES,
                );
                let page = page.await?;
                if page.first().is_none_or(|kept| kept.seq != next) {
                    let message = format!("The replica lacks entry {next}");
                    return Err(TaskError::storage(message));
                }
                next += page.len() as u64;
                entries.extend(page);
            }
        }
        Ok(entries)
    }

    /// The server's entries at `seqs`, by number, read a run at a time;
    /// `None` if its log lacks one.
    async fn fetch_entries(
        &self,
        seqs: Vec<u64>,
    ) -> Result<Option<BTreeMap<u64, LogEntry>>, TaskError> {
        let mut fetched = BTreeMap::new();
        for (first, count) in runs(&seqs) {
            let (mut next, end) = (first, first + count);
            while next < end {
                let limit = (end - next).min(Self::READ_PAGE.into());
                let after = next - 1;
                let path = format!("/log/read?after={after}&limit={limit}");
                let token = self.token().await?;
                let page = self
                    .bot
                    .get_at_most::<ReadResponse>(
                        &path,
                        Some(&token),
                        Self::MAX_READ_RESPONSE,
                    )
                    .await
                    .inspect_err(|e| self.forget_refused(&token, e))?;
                if self.reset(page.epoch).await? {
                    return Err(TaskError::Stopped);
                }
                let before = next;
                for entry in page.records.into_iter().take(limit as usize) {
                    if entry.seq != next {
                        return Ok(None);
                    }
                    next += 1;
                    fetched.insert(entry.seq, entry);
                }
                if next == before {
                    return Ok(None);
                }
            }
        }
        Ok(Some(fetched))
    }
}

impl Sync {
    /// The husk of the record that `kept` holds, or that the server's entry
    /// in `fetched` holds, for one kept by hash, sealed with `keys`.
    fn husk(
        &self,
        keys: &Keys,
        kept: &Kept,
        fetched: &BTreeMap<u64, LogEntry>,
    ) -> Result<SealedHusk, Unmade> {
        let seq = kept.seq;
        let fault = |why: &'static str| Unmade::Faults(vec![(seq, why)]);
        let sealed = match &kept.data {
            KeptData::Signed(sealed) => sealed,
            KeptData::Uncounted { hash } => {
                let entry = fetched.get(&seq).ok_or(Unmade::Differs)?;
                let sealed = &entry.data.0;
                let signed = self.log_key.open_record(sealed).ok();
                let (entry_hash, husk) = helpers::hashed(
                    &self.account_pk,
                    seq,
                    sealed,
                    signed.as_ref(),
                );
                if entry.at != kept.at || entry_hash != *hash {
                    return Err(Unmade::Differs);
                }
                if husk {
                    return Err(Unmade::Erased);
                }
                sealed
            }
            KeptData::Unsigned { .. } =>
                return Err(fault("an unsigned record is owed")),
        };
        let signed = self
            .log_key
            .open_record(sealed)
            .map_err(|_| fault("an owed record doesn't open"))?;
        let hash =
            erase::entry_hash(&self.account_pk, seq, sealed, Some(&signed));
        let record = erase::husk(&signed, seq, hash)
            .ok_or_else(|| fault("an owed record has nothing to erase"))?;
        let husk = keys
            .log
            .seal_record(&mut SysRng::new(), &keys.account, &record)
            .ok()
            .filter(|husk| husk.len() <= PurgeRequest::MAX_HUSK_LEN)
            .ok_or_else(|| fault("a husk is too long"))?;
        Ok(SealedHusk {
            seq,
            data: SealedRecord(husk),
        })
    }

    /// The husk in `entry`, the server's at the number of `kept`, if it may
    /// take the place of the record that `kept` holds: it is that record's
    /// husk, or the record is that husk already.
    fn husk_of(&self, kept: &Kept, entry: LogEntry) -> Option<Vec<u8>> {
        let KeptData::Signed(sealed) = &kept.data else {
            return None;
        };
        if entry.at != kept.at {
            return None;
        }
        let (pk, seq) = (&self.account_pk, kept.seq);
        let held = self.log_key.open_record(sealed).ok()?;
        let husk = entry.data.0;
        let holds = match held.husk_hash(pk, seq) {
            Some(_) => husk == *sealed,
            None => {
                let fetched = self.log_key.open_record(&husk).ok()?;
                let hash = erase::entry_hash(pk, seq, sealed, Some(&held));
                erase::replaces(pk, seq, &fetched, &held, hash)
            }
        };
        holds.then_some(husk)
    }
}

/// The numbers that a purge's `(first, count)` runs name.
fn named(runs: &[(u64, u64)]) -> Vec<u64> {
    let named = runs.iter().flat_map(|&(first, count)| first..first + count);
    named.collect()
}

/// `seqs`, ascending, as `(first, count)` runs.
fn runs(seqs: &[u64]) -> Vec<(u64, u64)> {
    let mut runs = Vec::<(u64, u64)>::new();
    for &seq in seqs {
        match runs.last_mut() {
            Some((first, count)) if *first + *count == seq => *count += 1,
            _ => runs.push((seq, 1)),
        }
    }
    runs
}

/// The first run of `seqs` as `(first, count)`, of at most `max`.
fn first_run(seqs: &BTreeSet<u64>, max: u64) -> Option<(u64, u64)> {
    let first = *seqs.first()?;
    let run = seqs.range(first..first + max).zip(first..);
    let count = run.take_while(|(seq, next)| **seq == *next).count();
    Some((first, count as u64))
}
