//! Sending lexe.bot the keys of machine homes added before it kept them. A
//! computer added then signs in with the account's agent key until lexe.bot
//! knows its home key, and only a device can vouch for that key. So once the
//! log is live, the device sends the key of each machine home that lexe.bot
//! lists without one, as the home's `home` record names it, never as a server
//! or a home says. It does so quietly, once a session for each home, again
//! after a failure that may pass. A server from before it kept keys lists no
//! `has_key`, which reads as false, so the device sends each machine home's
//! request once a session, which that server takes as a rename to the name it
//! already has.

use std::time::Duration;

use lexe_bot_core::{
    api::{BotErrorKind, HomeStatus, PutHomeRequest},
    ids::HomeId,
    log::HomeKind,
};

use crate::{
    account::AccountState,
    remote::{Ctx, TaskError, http::ApiError},
    view::SyncState,
};

impl AccountState {
    /// The machine homes that `listed`, lexe.bot's listing, shows without a
    /// key, each with the request that sends the key its `home` record
    /// names, or `None` if the log names no such machine home. Empty until
    /// the log is live. A home retired or being deleted is left out, as the
    /// request would add it back at lexe.bot.
    pub(super) fn owed_keys(
        &self,
        listed: &[HomeStatus],
    ) -> Vec<(HomeId, Option<PutHomeRequest>)> {
        if self.sync != SyncState::Live {
            return Vec::new();
        }
        listed
            .iter()
            .filter(|status| {
                status.kind == HomeKind::Machine && !status.has_key
            })
            .filter(|status| {
                !self.deletions.contains_key(&status.home)
                    && !self.deleted.contains(&status.home)
            })
            .filter_map(|status| {
                let request = match self.model.home(&status.home) {
                    Some(found) if found.retired => return None,
                    Some(found) if *found.home_kind == HomeKind::Machine =>
                        Some(PutHomeRequest {
                            kind: HomeKind::Machine,
                            // A server before key-only PUTs renames to this.
                            name: status.name.clone(),
                            new: false,
                            pk: Some(found.pk),
                        }),
                    _ => None,
                };
                Some((status.home, request))
            })
            .collect()
    }
}

impl Ctx {
    /// The first wait before a key is sent again, which doubles after each
    /// failure, up to [`Self::MAX_BACKOFF`].
    pub(super) const KEY_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(200),
        false => Duration::from_secs(1),
    };

    /// Sends lexe.bot, each in a task of its own, the key of each machine
    /// home that `listed` says it lacks, unless this session took that home
    /// up already.
    pub(super) fn send_owed_keys(&self, listed: &[HomeStatus]) {
        let owed = self.read_account(|account| account.state.owed_keys(listed));
        for (home, request) in owed.unwrap_or_default() {
            if request.is_none() {
                tracing::debug!(%home, "The log names no such machine home");
                continue;
            }
            if !self.lock().keys_taken.insert(home) {
                continue;
            }
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move { ctx.send_key(home).await }));
        }
    }

    /// Sends lexe.bot `home`'s key, again after each failure that may pass,
    /// until it is sent, refused or no longer owed. Once it isn't owed, as
    /// when the log is no longer live, a later listing takes it up again.
    async fn send_key(&self, home: HomeId) {
        let mut backoff = Self::KEY_RETRY;
        loop {
            // A lock or a sign-out raises the epoch before it ends the tasks.
            if self.check_current().is_err() {
                return;
            }
            let Some(request) = self.owed_key(home) else {
                self.lock().keys_taken.remove(&home);
                return;
            };
            let e = match self.put_key(home, &request).await {
                Ok(()) => return tracing::debug!(%home, "Sent the home's key"),
                Err(TaskError::Stopped) => return,
                Err(e) => e,
            };
            if !Self::key_may_pass(&e) {
                return Self::log_unsent(home, &e);
            }
            self.platform.sleep(Self::jittered(backoff)).await;
            backoff = (backoff * 2).min(Self::MAX_BACKOFF);
        }
    }

    /// The request that sends `home`'s key, if the last listing and the log
    /// say it is owed.
    fn owed_key(&self, home: HomeId) -> Option<PutHomeRequest> {
        let listed = self.lock().listed_homes.clone()?;
        let owed =
            self.read_account(|account| account.state.owed_keys(&listed));
        let (_, request) = owed.ok()?.into_iter().find(|(h, _)| *h == home)?;
        request
    }

    async fn put_key(
        &self,
        home: HomeId,
        request: &PutHomeRequest,
    ) -> Result<(), TaskError> {
        let token = self.token().await?;
        let path = format!("/homes/{home}");
        self.bot
            .put::<_, HomeStatus>(&path, request, Some(&token))
            .await?;
        Ok(())
    }

    /// Logs why `home`'s key isn't sent. lexe.bot's words in `e` came after
    /// the key and may quote it, so only `e`'s kind and code are logged.
    fn log_unsent(home: HomeId, e: &TaskError) {
        let kind = e.bot_kind();
        match kind {
            Some(BotErrorKind::Conflict) => tracing::warn!(
                %home,
                "lexe.bot keeps another key for this home, or this key for \
                 another home, so it isn't sent again"
            ),
            Some(BotErrorKind::NotFound) =>
                tracing::debug!(%home, "lexe.bot has no such home"),
            _ => {
                let code = match e {
                    TaskError::Api(e) => e.code(),
                    _ => None,
                };
                tracing::warn!(%home, ?kind, code, "Couldn't send the key");
            }
        }
    }

    /// Whether sending a key again may pass where it failed with `e`, as
    /// lexe.bot was out of reach, failed, or asked to slow down.
    fn key_may_pass(e: &TaskError) -> bool {
        match e {
            TaskError::Api(ApiError::Network { .. }) => true,
            TaskError::Api(ApiError::Refused {
                status: Some(status),
                ..
            }) => *status >= 500 || *status == 429,
            _ => false,
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::WriterId,
        log::{Body, Home, Record, SignedRecord, model::Model},
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::ed25519;
    use serde_json::Map;

    use super::*;
    use crate::{
        keys::{Device, Keys},
        view::DeletionState,
    };

    /// The name lexe.bot lists each home by, which the log's records don't
    /// have.
    const LISTED: &str = "Den laptop";

    /// A keyless machine home in the log is owed its record's key, under its
    /// listed name, and no other home is: none before the log is live, nor
    /// one keyed, the cloud home, nor one retired or being deleted.
    #[test]
    fn owes_only_a_keyless_machine_home_in_the_log() {
        let (mut state, pks) = logged([
            (1, HomeKind::Machine, false),
            (2, HomeKind::Machine, false),
            (3, HomeKind::Cloud, false),
            (4, HomeKind::Machine, true),
            (5, HomeKind::Machine, false),
            (6, HomeKind::Machine, false),
        ]);
        let keyless = |byte| listed(byte, HomeKind::Machine, false);
        let listing = [
            keyless(1),
            listed(2, HomeKind::Machine, true),
            listed(3, HomeKind::Cloud, false),
            keyless(4),
            keyless(5),
            keyless(6),
        ];
        state.deletions.insert(home(5), DeletionState::Asked);
        state.deleted.insert(home(6));
        let request = PutHomeRequest {
            kind: HomeKind::Machine,
            name: LISTED.to_owned(),
            new: false,
            pk: Some(pks[0]),
        };
        assert_eq!(state.owed_keys(&listing), [(home(1), Some(request))]);

        state.sync = SyncState::Connecting;
        assert!(state.owed_keys(&listing).is_empty());
    }

    /// A keyless machine home that the log doesn't name as one is owed no
    /// request: one the log lacks, or names as the cloud home.
    #[test]
    fn owes_no_request_for_a_home_the_log_doesnt_name() {
        let (state, _) = logged([(1, HomeKind::Cloud, false)]);
        let listing = [
            listed(1, HomeKind::Machine, false),
            listed(2, HomeKind::Machine, false),
        ];
        let owed = [(home(1), None), (home(2), None)];
        assert_eq!(state.owed_keys(&listing), owed);
    }

    fn home(byte: u8) -> HomeId {
        HomeId::from_array([byte; 16])
    }

    /// Listed by lexe.bot as [`LISTED`], of `kind`, with its key kept if
    /// `has_key`.
    fn listed(byte: u8, kind: HomeKind, has_key: bool) -> HomeStatus {
        HomeStatus {
            home: home(byte),
            kind,
            name: LISTED.to_owned(),
            connected: false,
            desktop: None,
            without_computer: None,
            next_wake: None,
            alarm: None,
            deleted: None,
            has_key,
        }
    }

    /// The account's state, its log live, with `homes` (each by its byte, of
    /// its kind, retired or not) as another device logged them, and their
    /// keys, in order.
    fn logged<const N: usize>(
        homes: [(u8, HomeKind, bool); N],
    ) -> (AccountState, [ed25519::PublicKey; N]) {
        let account = Keys::from_seed_bytes([1; 32]).account;
        // Writer ids that no home's id is, as a home can't log a `home`.
        let device = Device::with_writer(WriterId::from_array([0xa; 16]));
        let model = Model::new(*account.public_key(), 0);
        let mut state = AccountState::new(device, model);
        state.sync = SyncState::Live;
        let writer = WriterId::from_array([0xb; 16]);
        let pks = homes.map(|(byte, kind, retired)| {
            let pk = *ed25519::KeyPair::from_seed(&[byte; 32]).public_key();
            let body = Body::Home(Home {
                home: home(byte),
                home_kind: kind.into(),
                name: "Laptop".to_owned(),
                pk,
                retired,
                rest: Map::new(),
            });
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n: state.model.next_n(&writer),
                at: 0,
                body,
                device: None,
            };
            let signed = SignedRecord::sign(&account, record);
            let seq = state.model.seq() + 1;
            state.apply(seq, Some(signed), None, false).unwrap();
            let found = state.model.home(&home(byte));
            assert_eq!(found.map(|found| found.retired), Some(retired));
            pk
        });
        (state, pks)
    }
}
