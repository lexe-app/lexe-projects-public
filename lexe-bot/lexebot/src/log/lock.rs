//! The checks of a request outside a TEE (SPEC section 8, "The outside
//! route"). The server holds the log, and could withhold the record that
//! turned the account's lock on. So a request goes outside only while the
//! home follows a log that it checked, and that shows no sign of a record
//! withheld.

use std::sync::Arc;

use lexe_bot_core::{
    ids::HomeId,
    log::model::{Model, Skip},
};
use lexe_byte_array::ByteArray;
use tokio::time::{self, Instant};

use super::HomeLog;
use crate::{
    privacy,
    relocks::{Kept, Relocks},
};

/// The log of a home that enforces the account's lock and has a mark to
/// check. Only [`HomeLog::take_relocks`] makes one, so whatever asks for a
/// [`Lock`] can't be built on a home that wouldn't hear a relock.
#[derive(Clone)]
pub struct Lock(Arc<HomeLog>);

/// Why nothing may go outside now.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// The home stopped, or halted.
    Ended,
    /// The lock is on by the log, a relock waits, or one may be lost.
    Locked,
    /// A device's record count has a gap, where the server may have withheld
    /// a relock.
    Gap,
    /// The log doesn't read as one, or stopped showing the home its records.
    Unavailable,
    /// The home doesn't follow the live log, so it may have missed records.
    NotFollowing,
    /// The log isn't yet checked against the home's mark.
    Unchecked,
    /// A device read further than the home.
    Behind,
    /// The relocks that the home's computer keeps aren't read yet.
    KeptUnread,
}

impl Lock {
    pub(super) fn new(log: Arc<HomeLog>) -> Self {
        Self(log)
    }

    /// Why nothing may go outside now, if so. What a wait can't mend comes
    /// first.
    pub fn refusal(&self) -> Option<Refusal> {
        let log = &self.0;
        let seen = log.seen.read().unwrap();
        let model = &seen.model;
        let relocks = seen.relocks.as_ref();
        let kept = relocks.map_or(Kept::Lost, Relocks::kept);
        let locked =
            model.privacy().tee_only || relocks.is_none_or(Relocks::locks);

        let refusals = [
            (
                *log.closed.borrow() || log.halted().is_some(),
                Refusal::Ended,
            ),
            (locked, Refusal::Locked),
            (Self::has_gap(model), Refusal::Gap),
            (log.unavailable().is_some(), Refusal::Unavailable),
            (!*log.following.borrow(), Refusal::NotFollowing),
            (!log.is_checked(), Refusal::Unchecked),
            (seen.is_behind(), Refusal::Behind),
            (kept == Kept::Unread, Refusal::KeptUnread),
        ];
        let mut refusals = refusals.into_iter();
        refusals.find_map(|(refuses, why)| refuses.then_some(why))
    }

    /// Waits until `deadline` for the log to be read and checked, and fails
    /// with what still refuses then, or at once with what no wait mends.
    pub async fn admit(&self, deadline: Instant) -> Result<(), Refusal> {
        let settled = self.until(|refusal| match refusal {
            None => Some(Ok(())),
            Some(refusal) => (!refusal.may_pass()).then_some(Err(refusal)),
        });
        match time::timeout_at(deadline, settled).await {
            Ok(settled) => settled,
            Err(_) => self.refusal().map_or(Ok(()), Err),
        }
    }

    /// Resolves once a request that went out before its answer began must be
    /// cut off: nothing may go outside, or the home no longer follows the
    /// log, whose next record could be a relock.
    pub async fn revoked(&self) -> Refusal {
        self.until(|refusal| {
            refusal.filter(|refusal| {
                !refusal.may_pass() || *refusal == Refusal::NotFollowing
            })
        })
        .await
    }

    /// Resolves once nothing may go outside, whatever the home waits for.
    pub async fn closed(&self) {
        self.until(|refusal| {
            refusal.filter(|refusal| !refusal.may_pass()).map(drop)
        })
        .await
    }

    /// Whether a device's record count has a gap. A home changes no lock.
    fn has_gap(model: &Model) -> bool {
        model.skips().iter().any(|Skip { writer, .. }| {
            let home = HomeId::from_array(writer.to_array());
            model.home(&home).is_none()
        })
    }

    /// What `check` finds in [`Self::refusal`], looked at again at each
    /// change that could change it.
    async fn until<T>(
        &self,
        check: impl Fn(Option<Refusal>) -> Option<T>,
    ) -> T {
        let log = &self.0;
        let mut applied = log.applied.subscribe();
        let mut checked = log.checked.subscribe();
        let mut closed = log.closed.subscribe();
        let mut following = log.following.subscribe();
        let mut halted = log.halted.subscribe();
        let mut privacy = log.privacy.subscribe();
        let mut unavailable = log.unavailable.subscribe();
        loop {
            if let Some(found) = check(self.refusal()) {
                return found;
            }
            let changed = tokio::select! {
                changed = applied.changed() => changed,
                changed = checked.changed() => changed,
                changed = closed.changed() => changed,
                changed = following.changed() => changed,
                changed = halted.changed() => changed,
                changed = privacy.changed() => changed,
                changed = unavailable.changed() => changed,
            };
            changed.expect("The log holds the senders");
        }
    }
}

impl Refusal {
    pub const GAP: &str = "A change from one of your devices is missing from \
                           this account's history, so lexe.bot can't use \
                           models outside a TEE. Choose a TEE model.";
    pub const LATE: &str = "Couldn't check this account's privacy settings in \
                            time, so nothing was sent outside a TEE. Try \
                            again.";

    /// Whether a wait may mend it.
    pub fn may_pass(self) -> bool {
        !matches!(self, Self::Ended | Self::Locked | Self::Gap)
    }

    /// Why, for the person.
    pub fn words(self) -> &'static str {
        match self {
            Self::Locked => privacy::TEE_ONLY,
            Self::Gap => Self::GAP,
            Self::Ended
            | Self::Unavailable
            | Self::NotFollowing
            | Self::Unchecked
            | Self::Behind
            | Self::KeptUnread => Self::LATE,
        }
    }
}

#[cfg(test)]
pub mod test {
    use std::time::Duration;

    use lexe_bot_core::{
        api::BotErrorKind,
        ids::ChatId,
        log::{Body, HomeKind, Privacy, PrivacyChange, PrivacyRevision},
    };
    use lexe_crypto::rng::SysRng;
    use reqwest::StatusCode;
    use tokio::task::AbortHandle;

    use super::*;
    use crate::{
        log::{Gate, test::unread_cloud_log},
        test_utils::{self, Account, Device, backend::FakeBackend},
    };

    /// A cloud home's log, and a device that writes to it.
    pub struct World {
        pub fake: FakeBackend,
        pub account: Account,
        pub device: Device,
        pub log: Arc<HomeLog>,
        pub lock: Lock,
        following: Option<AbortHandle>,
    }

    impl World {
        pub fn home() -> HomeId {
            HomeId::from_array([0x99; 16])
        }

        /// A log whose lock is off and whose every check passes.
        pub async fn open() -> Self {
            let mut world = Self::unchecked().await;
            world.follow();
            world.log.check(None);
            world.log.take_kept_relocks(Some(Vec::new()));
            let soon = Instant::now() + Duration::from_secs(10);
            let admitted = world.lock.admit(soon).await;
            assert_eq!(admitted, Ok(()));
            world
        }

        /// A log whose lock is off, read but not yet checked or followed.
        async fn unchecked() -> Self {
            let fake = FakeBackend::start().await;
            let account = Account::new();
            let mut device = Device::new(&account);
            device.add_home(&fake, Self::home(), HomeKind::Cloud, "Cloud");
            device.write(&fake, Self::edit(None, false));
            let log = unread_cloud_log(&fake, &account, Gate::Disk);
            let lock = log.take_relocks().unwrap();
            log.catch_up().await.unwrap();
            Self {
                fake,
                account,
                device,
                log,
                lock,
                following: None,
            }
        }

        fn follow(&mut self) {
            let following = tokio::spawn(self.log.clone().follow());
            self.following = Some(following.abort_handle());
        }

        /// Turns the account's lock on or off in the log.
        pub fn set_tee_only(&mut self, on: bool) {
            let model = test_utils::model(&self.fake, &self.account);
            let edit = Self::edit(model.privacy().revision, on);
            self.device.write(&self.fake, edit);
        }

        /// Waits until the checks refuse so.
        pub async fn refuses(&self, refusal: Option<Refusal>) {
            let found =
                self.lock.until(|found| (found == refusal).then_some(()));
            within(found).await;
        }

        /// The edit that turns the lock on or off. The log heeds one that
        /// turns it off only `after` its last edit.
        fn edit(after: Option<PrivacyRevision>, on: bool) -> Body {
            let change = PrivacyChange::TeeOnly(on);
            Body::Privacy(Privacy::V1 { after, change })
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            if let Some(following) = &self.following {
                following.abort();
            }
        }
    }

    pub async fn within<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .expect("Should have ended")
    }

    fn some_body() -> Body {
        let chat = ChatId::from_rng(&mut SysRng::new());
        Body::Delete { chat }
    }

    #[tokio::test]
    async fn nothing_goes_outside_until_every_check_passes() {
        let mut world = World::unchecked().await;
        assert_eq!(world.lock.refusal(), Some(Refusal::NotFollowing));
        world.follow();
        world.refuses(Some(Refusal::Unchecked)).await;
        world.log.check(None);
        assert_eq!(world.lock.refusal(), Some(Refusal::KeptUnread));
        world.log.take_kept_relocks(Some(Vec::new()));
        assert_eq!(world.lock.refusal(), None);
    }

    #[tokio::test]
    async fn a_lock_in_the_log_refuses() {
        let mut world = World::open().await;
        world.set_tee_only(true);
        world.refuses(Some(Refusal::Locked)).await;
        world.set_tee_only(false);
        world.refuses(None).await;
    }

    #[tokio::test]
    async fn a_relock_refuses_until_the_log_has_it() {
        let mut world = World::open().await;
        let (_, relock, sealed) = world.device.relock();
        world.log.relock(relock);
        assert_eq!(world.lock.refusal(), Some(Refusal::Locked));
        world.fake.append(vec![sealed]);
        world.set_tee_only(false);
        world.refuses(None).await;
    }

    /// Relocks that the home kept, but can't read, may hold one that the
    /// server withholds.
    #[tokio::test]
    async fn lost_relocks_refuse_until_the_log_locks() {
        let mut world = World::open().await;
        world.log.take_kept_relocks(None);
        assert_eq!(world.lock.refusal(), Some(Refusal::Locked));
        assert!(!world.log.replaces_kept_relocks());

        world.set_tee_only(true);
        world.set_tee_only(false);
        world.refuses(None).await;
        assert!(world.log.replaces_kept_relocks());
    }

    #[tokio::test]
    async fn a_gap_in_a_devices_count_refuses() {
        let mut world = World::open().await;
        // A home changes no lock.
        let other = HomeId::from_array([0x98; 16]);
        let kind = HomeKind::Cloud;
        world.device.add_home(&world.fake, other, kind, "Other");
        let mut home = Device::as_home(&world.account, other, kind);
        home.seal(some_body());
        home.write(&world.fake, some_body());
        world.device.write(&world.fake, some_body());
        let last = world.fake.log().len() as u64;
        let mut applied = world.log.subscribe();
        within(applied.wait_for(|seq| *seq >= last)).await.unwrap();
        assert_eq!(world.lock.refusal(), None);

        world.device.seal(some_body());
        world.device.write(&world.fake, some_body());
        world.refuses(Some(Refusal::Gap)).await;
    }

    #[tokio::test]
    async fn a_log_that_reads_as_none_refuses() {
        let world = World::open().await;
        world.log.note_broken(Some("Broken".to_owned()));
        assert_eq!(world.lock.refusal(), Some(Refusal::Unavailable));
        world.log.note_broken(None);
        assert_eq!(world.lock.refusal(), None);
    }

    #[tokio::test]
    async fn a_devices_mark_past_the_homes_refuses() {
        let mut world = World::open().await;
        world.device.write(&world.fake, some_body());
        let last = world.fake.log().len() as u64;
        let mark = test_utils::seen(&world.fake, &world.account, last);
        world.log.vouch(Some(mark));
        assert_eq!(world.lock.refusal(), Some(Refusal::Behind));
        world.refuses(None).await;
    }

    #[tokio::test]
    async fn a_halted_or_stopped_home_refuses() {
        let world = World::open().await;
        world.log.halt("Why", "detail");
        assert_eq!(world.lock.refusal(), Some(Refusal::Ended));

        let world = World::open().await;
        world.log.close();
        assert_eq!(world.lock.refusal(), Some(Refusal::Ended));
    }

    /// A home that the server cuts off from its log could miss a lock, and
    /// once it follows the log again it has read what it missed.
    #[tokio::test]
    async fn a_home_cut_off_from_its_log_refuses() {
        let mut world = World::open().await;
        world.fake.stop_listening().await;
        world.fake.restart();
        assert_eq!(within(world.lock.revoked()).await, Refusal::NotFollowing);
        let waited = world.lock.admit(Instant::now()).await;
        assert_eq!(waited, Err(Refusal::NotFollowing));

        world.set_tee_only(true);
        world.fake.listen_again().await;
        let soon = Instant::now() + Duration::from_secs(10);
        let waited = world.lock.admit(soon).await;
        assert_eq!(waited, Err(Refusal::Locked));
    }

    /// A record may come between the home's read and its socket's opening,
    /// so the home reads once more behind the socket.
    #[tokio::test]
    async fn a_home_follows_only_after_a_read_behind_its_socket() {
        let mut world = World::unchecked().await;
        world.log.check(None);
        world.log.take_kept_relocks(Some(Vec::new()));
        // The first read brings this record, and the second then starts
        // from it.
        let read = world.fake.log().len() as u64;
        world.device.write(&world.fake, some_body());
        world.fake.refuse_reads(
            read,
            StatusCode::SERVICE_UNAVAILABLE,
            BotErrorKind::Server,
        );
        world.follow();
        within(world.fake.wait_refused_reads(1)).await;
        assert_eq!(world.lock.refusal(), Some(Refusal::NotFollowing));
        world.fake.let_reads_through();
        world.refuses(None).await;
    }

    /// A live log that jumps ahead shows the home that it missed a record,
    /// perhaps a lock. So nothing goes outside until the home has read it.
    #[tokio::test]
    async fn a_home_that_missed_a_record_refuses_until_it_read_it() {
        let mut world = World::open().await;
        let records = [(); 2].map(|()| world.device.seal(some_body()).1);
        // The home's read waits for one more, which never comes.
        world.fake.hold_reads(2);
        world.fake.skip_live(1);
        world.fake.append(records.into());
        within(world.fake.wait_reads_left(1)).await;
        assert_eq!(world.lock.refusal(), Some(Refusal::NotFollowing));

        world.fake.hold_reads(0);
        world.refuses(None).await;
        let read = world.log.read(Model::seq);
        assert_eq!(read, world.fake.log().len() as u64);
    }

    /// What no wait mends refuses at once.
    #[tokio::test]
    async fn a_locked_account_is_refused_without_a_wait() {
        let mut world = World::unchecked().await;
        world.set_tee_only(true);
        world.log.catch_up().await.unwrap();
        let late = Instant::now() + Duration::from_secs(3600);
        let refused = within(world.lock.admit(late)).await;
        assert_eq!(refused, Err(Refusal::Locked));
    }
}
