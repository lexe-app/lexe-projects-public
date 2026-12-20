//! The cloud home: a lexe.cloud desktop that lexe.bot's backend sponsors.
//! The backend wakes it; then this client, as the desktop's user, waits for
//! its host, verifies the host's attestation against the release log the
//! client's [`Config`](crate::config::Config) pins, and provisions it through
//! lexe.cloud's relay with the host secret and the `lexe-bot` service, whose
//! config it writes. hostd starts `lexebot` then, without waiting for the disk.
//!
//! The relay is untrusted: what it relays is verified here, and the host
//! secret goes sealed to a key the attested host signed.

use std::{
    collections::btree_map::Entry,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use dcap_qvl::QuoteCollateralV3;
use der::Decode;
use futures_util::{FutureExt, TryFutureExt, future};
use lexe_bot_core::{
    api::{
        BotErrorKind, DesktopState, Empty, HomeConfig, HomeStatus,
        PlacedDesktop, PutDesktopRequest, StartTimings, WakeResponse,
        WakeTimings,
    },
    ids::HomeId,
};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{Expect, ReleasePolicy};
use lexe_cloud_core::{
    api::{
        AttestRequest, AuthRequest, AuthResponse, Placement, SignedPayload,
        SignedRequest, WakeFailure,
    },
    attest::{AttestationDoc, Nonce},
    hostd_api::{
        ContainerService, HostdErrorKind, ProvisionRequest, ProvisionWait,
    },
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::UserPk,
    kms::TargetPolicy,
    log::{Floor, LogPolicy},
    measure::Sha256Digest,
    provision::{DataDiskState, ProvisionKeyRequest, ProvisionKeyResponse},
    session::TrustPolicy,
};
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_sha256::sha256;
use serde::Deserialize;
use x509_cert::Certificate;

use crate::{
    account::{Credits, ReadyWake, RefusedWake},
    config::Environment,
    platform::BoxFuture,
    remote::{
        Ctx, TaskError, Token, fresh,
        http::{ApiError, Server},
    },
    verification::{Host, Proof},
    view::{ErrorKind, ErrorView, HomeState, SyncState, WakeStep},
};

/// The relay's answer to `POST /relay/{instance}/attest`: lexe.cloud's
/// backend's `RelayedAttestation`, which no public crate defines.
#[derive(Deserialize)]
struct RelayedAttestation {
    doc: AttestationDoc,
    /// The DER certificate hostd presented to the relay.
    #[serde(with = "lexe_serde::base64_or_bytes")]
    tls_cert: Vec<u8>,
    /// Intel's collateral for the TD quote; `None` for a fake host.
    collateral: Option<QuoteCollateralV3>,
    /// What lexe.cloud trusts, whose proof and revocations a client checks
    /// against its own pinned log.
    policy: TrustPolicy,
}

/// lexe.cloud's `Desktop`, as `GET /api/v1/desktop` answers: only the
/// fields the client uses, with room for a state a later lexe.cloud adds.
#[derive(Deserialize)]
pub(super) struct Desktop {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub state: DesktopState,
    pub placement: Option<Placement>,
    /// Why its last wake failed, while it is asleep after one that did. An
    /// older lexe.cloud sends none.
    #[serde(default)]
    pub wake_failure: Option<WakeFailure>,
}

impl Desktop {
    /// Whether it is asleep or going to sleep, which no placement follows
    /// without a new wake.
    pub fn asleep(&self) -> bool {
        matches!(self.state, DesktopState::Asleep | DesktopState::Sleeping)
    }
}

/// How a wake that didn't fail ended.
enum Woken {
    /// The home is starting, or its session is open.
    Up,
    /// The home's computer went to sleep, or was deleted, after the wake.
    Slept,
}

/// How a wake's wait for its desktop's host ended.
enum Placed {
    /// The host is ready to be provisioned.
    Ready(PlacedDesktop),
    /// The desktop was deleted after it was woken, or went to sleep before
    /// the wake knew its host boots.
    Slept,
    /// The desktop went to sleep, as lexe.cloud gave up on the wake for the
    /// reason it says.
    GaveUp(WakeFailure),
    /// The desktop went to sleep while its host booted, with no reason said,
    /// as lexe.cloud gave up on the host or held the desktop for want of
    /// credit.
    Unbooted,
    /// The wake found the desktop going to sleep, which woke nothing, and
    /// it is asleep now.
    Unwoken,
}

/// hostd's `TenantStatus`, as lexe.cloud's relay passes it: only the fields
/// the client uses.
#[derive(Deserialize)]
struct TenantStatus {
    tenant_id: ContainerId,
    #[serde(flatten)]
    state: TenantState,
}

/// hostd's `TenantState`, with room for a state a later hostd adds.
#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum TenantState {
    WaitingForDisk,
    Starting,
    Running,
    Failed {
        message: String,
    },
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A host that passed verification.
pub(super) struct Attested {
    /// The nonce it was verified with, which provisioning names.
    pub nonce: Nonce,
    /// Its attested certificate's key: an uncompressed SEC1 P-256 point.
    pub host_pk: Vec<u8>,
    /// Its VM, by its AK certificate, if its evidence names one.
    pub vm: Option<Sha256Digest>,
    /// What it was verified by, which a key host must release deposits by.
    pub trusted: TargetPolicy,
}

impl Ctx {
    /// The service hostd runs for the cloud home.
    const SERVICE: &str = "lexe-bot";
    /// How long a desktop may take to reach a host, which may have to boot.
    const PLACEMENT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
    /// How often the desktop is read until its host is ready: every
    /// [`Self::PLACEMENT_POLL_EARLY`] in the first [`Self::PLACEMENT_EARLY`]
    /// after the wake was asked for, when a host that is up readies it, and
    /// every [`Self::PLACEMENT_POLL`] after, or from the start of a wake
    /// whose answer says its host boots, which the home shows as
    /// [`WakeStep::Booting`].
    const PLACEMENT_EARLY: Duration = Duration::from_secs(10);
    const PLACEMENT_POLL_EARLY: Duration = Duration::from_millis(500);
    const PLACEMENT_POLL: Duration = Duration::from_secs(2);
    /// How long a wake's report waits, once its session opens, for the
    /// session's first delta.
    pub(super) const FIRST_DELTA_WAIT: Duration = match cfg!(test) {
        true => Duration::from_millis(300),
        false => Duration::from_secs(30),
    };
    /// How often a provisioned tenant is read until its disk is open, and
    /// for how long at most.
    const FOLLOW_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(20),
        false => Duration::from_secs(3),
    };
    const FOLLOW_BOUND: Duration = match cfg!(test) {
        true => Duration::from_secs(3),
        false => Duration::from_secs(5 * 60),
    };
    /// How long a wake that failed for a reason that may pass waits before
    /// each next try, before jitter: about two minutes in all.
    pub(super) const WAKE_RETRIES: [Duration; 7] = match cfg!(test) {
        true => [
            Duration::from_millis(20),
            Duration::from_millis(40),
            Duration::from_millis(80),
            Duration::from_millis(150),
            Duration::from_millis(300),
            Duration::from_millis(300),
            Duration::from_millis(300),
        ],
        false => [
            Duration::from_secs(2),
            Duration::from_secs(4),
            Duration::from_secs(8),
            Duration::from_secs(15),
            Duration::from_secs(30),
            Duration::from_secs(30),
            Duration::from_secs(30),
        ],
    };
    /// How long after its first try a wake may start its last, which bounds
    /// a wake whose tries are slow to fail: a wait that would end later
    /// ends then.
    pub(super) const WAKE_RETRY_FOR: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(2 * 60),
    };
    /// How often a wake waiting to try again looks for what ends the wait.
    const WAKE_RETRY_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(1),
    };

    /// Wakes cloud home `home`, and provisions its host, reporting each
    /// step in the home's state. A home with no computer is made one first
    /// if `make`, as for the user's use, and else left as it is; so is a
    /// home whose session is open.
    ///
    /// A wake that fails for a reason that may pass is tried again, as
    /// [`Self::wake_retrying`] says, and shows its steps until the last try.
    ///
    /// A wake asked for while another runs joins it: unless that one woke
    /// the home, one more runs after it, which makes a computer if any that
    /// joined would.
    pub(super) async fn wake(&self, home: HomeId, mut make: bool) {
        let left = |make: bool| {
            let computerless =
                self.read_account(|a| a.state.has_no_computer(&home));
            !make && computerless.unwrap_or(false)
        };
        if !self.is_cloud(home) || left(make) || !self.join_wake(home, make) {
            return;
        }
        self.show_waking(home);
        loop {
            self.lock().failed_starts.remove(&home);
            let woken = self.wake_retrying(home, &mut make).await;
            let asked = self.lock().waking.remove(&home).flatten();
            let done = matches!(woken, Ok(Woken::Up) | Err(TaskError::Stopped));
            // A wake that got the home up is reported once its session's
            // steps are timed.
            if !matches!(woken, Ok(Woken::Up)) {
                self.report_wake(home);
            }
            self.end_wake(home, make, woken).await;

            let again = asked.filter(|&asked| !done && !left(asked));
            match again {
                Some(again) if self.join_wake(home, again) => make = again,
                _ => break,
            }
        }
        self.show_waking(home);
    }

    /// Has cloud home `home` ready for what the user does next: unless it
    /// is online, wakes it, making it a computer if `make`, once a read
    /// finds the account may spend.
    pub(super) fn make_ready(&self, home: HomeId, make: bool) {
        if self.is_online(home) || !self.is_cloud(home) {
            return;
        }
        let now = self.platform.now_ms();
        let ready =
            self.update_account(|a| a.state.ready_wake(now, home, make));
        let ctx = self.clone();
        let task: BoxFuture<'static, ()> = match ready {
            Some(ReadyWake::Now) =>
                Box::pin(
                    async move { ctx.wake_unless_starting(home, make).await },
                ),
            Some(ReadyWake::AfterRead) =>
                Box::pin(async move { ctx.wake_after_read().await }),
            Some(ReadyWake::Skip) | None => return,
        };
        self.spawn_task(task);
    }

    /// Wakes `home` as [`Self::wake`] does, unless a wake by this client
    /// ended and left it starting. Only the user's own wake places and
    /// provisions such a home again.
    pub(super) async fn wake_unless_starting(&self, home: HomeId, make: bool) {
        let woken =
            !self.lock().waking.contains_key(&home) && self.is_starting(home);
        if !woken {
            self.wake(home, make).await;
        }
    }

    /// Notes in the deposit check whether this device wakes cloud home
    /// `home` or follows its start, which the deposit's line reads.
    fn show_waking(&self, home: HomeId) {
        let waking = {
            let shared = self.lock();
            shared.waking.contains_key(&home)
                || shared.following.contains_key(&home)
        };
        self.update_account(|account| {
            account.state.deposit_check.waking = waking;
        });
    }

    /// Marks `home` waking, by this task: `false` if another wakes it
    /// already, which this one joins, asking it to make a computer if
    /// `make`.
    fn join_wake(&self, home: HomeId, make: bool) -> bool {
        match self.lock().waking.entry(home) {
            Entry::Occupied(mut joined) => {
                let asked = joined.get_mut();
                *asked = Some(asked.unwrap_or(false) || make);
                false
            }
            Entry::Vacant(waking) => {
                waking.insert(None);
                true
            }
        }
    }

    /// Wakes `home` as [`Self::wake_cloud`] does, trying again after each
    /// wait of [`Self::WAKE_RETRIES`], jittered, while it fails for a reason
    /// that may pass, up to [`Self::WAKE_RETRY_FOR`] after the first try.
    /// lexe.bot takes only four wake reports a minute, so only the last try
    /// is reported, by [`Self::wake`].
    async fn wake_retrying(
        &self,
        home: HomeId,
        make: &mut bool,
    ) -> Result<Woken, TaskError> {
        let retry_for = Self::WAKE_RETRY_FOR.as_millis() as u64;
        let until = self.platform.now_ms() + retry_for;
        for wait in Self::WAKE_RETRIES {
            let e = match self.wake_cloud(home, *make).await {
                Err(e) if e.may_pass() => e,
                woken => return woken,
            };
            let left = until.saturating_sub(self.platform.now_ms());
            if left == 0 {
                return Err(e);
            }
            let wait = Self::jittered(wait).min(Duration::from_millis(left));
            tracing::warn!(
                "Waking home {home} failed, trying again in {wait:?}: {e}"
            );
            if self.wait_to_wake(home, wait, make).await? {
                return Ok(Woken::Up);
            }
        }
        self.wake_cloud(home, *make).await
    }

    /// Waits `wait` before the next try of a wake of `home`: `true` if the
    /// home is up meanwhile, as another device woke it. A wake asked for
    /// meanwhile, which joins this one, ends the wait, and the next try
    /// makes a computer if that one would. Once the sync is offline, the
    /// wait fails as lexe.bot's absence does, which [`Self::rejoined`]
    /// heals.
    async fn wait_to_wake(
        &self,
        home: HomeId,
        wait: Duration,
        make: &mut bool,
    ) -> Result<bool, TaskError> {
        let until = self.platform.now_ms() + wait.as_millis() as u64;
        loop {
            if self.is_online(home) {
                return Ok(true);
            }
            let offline = self.read_account(|a| {
                matches!(a.state.sync, SyncState::Offline { .. })
            })?;
            if offline {
                return Err(self.bot.unreachable("The sync is offline").into());
            }
            let asked =
                self.lock().waking.get_mut(&home).and_then(Option::take);
            if let Some(asked) = asked {
                *make |= asked;
                return Ok(false);
            }
            let left = until.saturating_sub(self.platform.now_ms());
            if left == 0 {
                return Ok(false);
            }
            let poll = Duration::from_millis(left).min(Self::WAKE_RETRY_POLL);
            self.platform.sleep(poll).await;
        }
    }

    /// Shows how a wake of `home` ended, `woken`. A session that waits for
    /// the wake to try again tries now.
    async fn end_wake(
        &self,
        home: HomeId,
        make: bool,
        woken: Result<Woken, TaskError>,
    ) {
        self.retry_session(home);
        match woken {
            Ok(Woken::Up) => {
                self.update_account(|account| {
                    account.state.refused_wake = None;
                });
            }
            Ok(Woken::Slept) => self.show_slept(home),
            Err(TaskError::Stopped) => (),
            // A stale status hid that it has no computer, so it shows as the
            // server now says; a failed read, as the homes' poll's, shows
            // nothing.
            Err(TaskError::Api(e))
                if !make && e.bot_kind() == Some(BotErrorKind::NoComputer) =>
            {
                let _ = self.read_homes().await;
            }
            // lexe.bot's absence, which the sync says, is no failure of the
            // home's: it shows as before its state was known, until the
            // homes are read again, or connecting if it rejoins.
            Err(e) if e.bot_unreachable() => {
                if self.end_start(home) {
                    return self.set_home_state(home, HomeState::Connecting);
                }
                self.update_account(|account| {
                    account.state.home_states.remove(&home);
                    account.state.starting_over.remove(&home);
                });
            }
            Err(e) => {
                self.end_start(home);
                // lexe.cloud's relay passes on the host's own error, whose
                // code says when no slot is free, and lexe.bot's own kind
                // says when lexe.cloud has no host free; each answers any
                // other 503 alike, whether full or unreachable.
                let no_slot = HostdErrorKind::NoFreeSlot.code();
                let error = match &e {
                    TaskError::Api(ApiError::Refused {
                        server: Server::Cloud,
                        code,
                        ..
                    }) if *code == no_slot => ErrorView::no_host_room(),
                    TaskError::Api(e)
                        if e.bot_kind()
                            == Some(BotErrorKind::NoHostCapacity) =>
                        ErrorView::no_host_room(),
                    TaskError::Api(e)
                        if e.bot_kind()
                            == Some(BotErrorKind::SignupPending) =>
                        ErrorView::new(
                            ErrorKind::Other,
                            "Another device is setting up a new computer for \
                             Cloud. Try again in a minute.",
                        ),
                    TaskError::Api(ApiError::Refused {
                        status: Some(503),
                        ..
                    }) => ErrorView::new(
                        ErrorKind::Other,
                        "lexe.cloud is full or can't be reached, so Cloud \
                         can't start now. Try again in a few minutes.",
                    ),
                    e => e.view(),
                };
                if error.kind == ErrorKind::NoCredit {
                    self.update_account(|account| {
                        account.state.refused_wake = Some(RefusedWake::Unread);
                    });
                    self.refresh_credit();
                }
                self.fail_start(home, error);
            }
        }
    }

    async fn wake_cloud(
        &self,
        home: HomeId,
        make: bool,
    ) -> Result<Woken, TaskError> {
        let began = self.platform.now_ms();
        // A home whose session is open is up, as one that started meanwhile.
        if self.is_online(home) {
            return Ok(Woken::Up);
        }
        let step = |step| self.wake_step(home, step, began);
        let timed = (began, WakeTimings::default());
        self.lock().timed_wakes.insert(home, timed);

        // The session opens now, and the relay holds it until `lexebot`
        // joins, so it opens once `lexebot` is up.
        step(WakeStep::Placing);
        self.connect(home);
        let token = self.token().await?;
        if make && self.read_account(|a| a.state.has_no_computer(&home))? {
            self.make_computer(home, &token).await?;
        }
        let path = format!("/homes/{home}/wake");
        let post = || {
            self.bot
                .post::<_, WakeResponse>(&path, &Empty {}, Some(&token))
                .inspect_ok(|_| self.time_wake(home, |t| &mut t.answered_ms))
        };
        // Each wake answers with when it was asked for, in unix
        // milliseconds, after any computer was made.
        let wake = async || -> Result<(WakeResponse, u64), TaskError> {
            // lexe.cloud's token, which all that follows needs, is asked for
            // beside the wake. A failed ask fails where it is next needed.
            let warm = self.cloud_token().map(|token| {
                if token.is_ok() {
                    self.time_wake(home, |t| &mut t.cloud_token_ms);
                }
                Ok(())
            });
            let asked = self.platform.now_ms();
            let posted = future::try_join(post(), warm).await;
            match posted.map(|(status, ())| status) {
                // A stale status hid that it has no computer, so read it
                // again, make it one and wake it once more.
                Err(e)
                    if make
                        && e.bot_kind() == Some(BotErrorKind::NoComputer) =>
                {
                    self.read_homes().await?;
                    self.make_computer(home, &token).await?;
                    let asked = self.platform.now_ms();
                    Ok((post().await?, asked))
                }
                woken => Ok((woken?, asked)),
            }
        };
        let (woken, mut woke_at) = wake().await?;
        self.expect_start(home);
        let timeout = Self::PLACEMENT_TIMEOUT.as_millis() as u64;
        let until = self.platform.now_ms() + timeout;

        // A wake that finds the desktop going to sleep wakes nothing, so it
        // asks again once the desktop is asleep. A sleep after that came
        // after this wake, so ends it.
        let state = woken.status.desktop;
        let mut woke = state != Some(DesktopState::Sleeping);

        // A host ready by the wake's answer needs no read of the desktop.
        let placing =
            matches!(state, Some(DesktopState::Waking | DesktopState::Awake));
        let mut booting = Self::boots(&woken);
        let ready = woken.placed.filter(|p| placing && p.placement.host_ready);
        let placed = match ready {
            Some(placed) => placed,
            None => loop {
                if booting {
                    step(WakeStep::Booting);
                }
                let placed = self.placed(woke_at, until, woke, booting, &step);
                match placed.await? {
                    Placed::Ready(placed) => break placed,
                    Placed::Slept => return Ok(Woken::Slept),
                    Placed::GaveUp(failure) =>
                        return Err(Self::gave_up(failure)),
                    Placed::Unbooted => return self.unbooted().await,
                    Placed::Unwoken => {
                        let (rewoken, at) = wake().await?;
                        self.expect_start(home);
                        (woke_at, woke) = (at, true);
                        booting = Self::boots(&rewoken);
                    }
                }
            },
        };
        self.time_wake(home, |t| &mut t.host_ready_ms);
        if self.is_online(home) {
            return Ok(Woken::Up);
        }

        self.start_tenant(home, placed, &step).await?;
        self.expect_start(home);

        // `lexebot` starts now: its session follows once it is up.
        step(WakeStep::Starting);
        self.connect(home);
        Ok(Woken::Up)
    }

    /// Has the host of `home`'s desktop, `placed`, run its tenant, unless
    /// it is provisioned already, and follows the tenant.
    async fn start_tenant(
        &self,
        home: HomeId,
        placed: PlacedDesktop,
        step: &impl Fn(WakeStep),
    ) -> Result<(), TaskError> {
        // A tenant provisioned already, by this device or another, has the
        // host secret and starts by itself. Provisioning it again would find
        // its disk only as its start left it, blank if the start formatted
        // it, which reads as the home's disk gone missing.
        let (instance, tenant) =
            (placed.instance_id, placed.placement.container_id);
        let key_request = ProvisionKeyRequest {
            container_id: tenant,
            instance_id: instance,
            data_disk_id: placed.data_disk_id,
            nonce: Nonce::new(SysRng::new().gen_bytes()),
        };
        let attest = format!("/relay/{instance}/attest");
        self.provision_host(
            home,
            self.verify_host(home, &attest, key_request.nonce),
            self.provision_key(&key_request),
            self.provisioned(instance, tenant),
            async |key, attested| {
                self.provision(home, &key_request, key, &attested).await
            },
            step,
        )
        .await?;
        self.follow_tenant(home, instance, tenant, placed.data_disk_id);
        Ok(())
    }

    /// Has `home`'s host run `lexebot`, unless `running` finds it provisioned
    /// there already, by this device or another: once `verify` verified the
    /// host, `provision` seals what it needs to the key that `key` fetches.
    /// Few wakes find it running, so the host is verified and its key
    /// fetched while `running` reads, and both are dropped if it runs.
    async fn provision_host<K>(
        &self,
        home: HomeId,
        verify: impl Future<Output = Result<Attested, TaskError>>,
        key: impl Future<Output = Result<K, TaskError>>,
        running: impl Future<Output = bool>,
        provision: impl AsyncFnOnce(K, Attested) -> Result<(), TaskError>,
        step: &impl Fn(WakeStep),
    ) -> Result<(), TaskError> {
        let key = key
            .inspect_ok(|_| self.time_wake(home, |t| &mut t.provision_key_ms));
        let (host_reads, dropper) =
            future::abortable(future::try_join(verify, key));
        let running = async {
            let running = running.await;
            match running {
                true => dropper.abort(),
                false => step(WakeStep::Verifying),
            }
            running
        };
        let (running, host_reads) = future::join(running, host_reads).await;
        if running {
            return Ok(());
        }
        // Only a running `lexebot` drops the host's reads.
        let (attested, key) = host_reads.map_err(|_| TaskError::Stopped)??;

        step(WakeStep::Provisioning);
        provision(key, attested).await?;
        self.time_wake(home, |t| &mut t.sealed_ms);
        self.check_current()
    }

    /// Whether `woken`, a wake's answer, says the desktop waits for a host
    /// that boots. lexe.cloud's `host_ready` says whether the host is up,
    /// whatever the desktop's disk, so a host not ready boots.
    fn boots(woken: &WakeResponse) -> bool {
        let placing = matches!(
            woken.status.desktop,
            Some(DesktopState::Waking | DesktopState::Awake)
        );
        let unready = woken
            .placed
            .as_ref()
            .is_some_and(|p| !p.placement.host_ready);
        placing && unready
    }

    /// The failure of a wake that lexe.cloud gave up on for `failure`. A
    /// reason this version doesn't know reads as the host's.
    fn gave_up(failure: WakeFailure) -> TaskError {
        let error = match failure {
            WakeFailure::NoCapacity => ErrorView::no_host_room(),
            WakeFailure::HostFailed | WakeFailure::Other =>
                ErrorView::host_never_started(),
        };
        TaskError::Other(error)
    }

    /// Ends a wake whose desktop went to sleep while its host booted. A read
    /// of the credit tells whether lexe.cloud held the account for want of
    /// credit, which leaves the home asleep. Otherwise lexe.cloud gave up on
    /// the host, so the wake failed.
    async fn unbooted(&self) -> Result<Woken, TaskError> {
        let found = self.read_bot_account().await;
        let held =
            found.is_ok_and(|found| Credits::from(&found).why_out().is_some());
        match held {
            true => Ok(Woken::Slept),
            false => Err(TaskError::Other(ErrorView::host_never_started())),
        }
    }

    /// Shows `step` of a wake of `home` that began at `began`, in unix
    /// milliseconds, unless its session is open, which says more.
    fn wake_step(&self, home: HomeId, step: WakeStep, began: u64) {
        let ms = self.platform.now_ms().saturating_sub(began);
        self.update_account(|account| {
            let shown = account.state.home_states.get(&home);
            if !matches!(shown, Some(HomeState::Online { .. })) {
                tracing::info!("Waking home {home}: {step:?} at {ms} ms");
                let waking = HomeState::Waking { step };
                account.state.set_home_state(home, waking);
            }
        });
    }

    /// Makes cloud home `home`, whose computer was deleted, a new one:
    /// lexe.bot signs its lexe.cloud user up again, by a grant as sign-up's.
    async fn make_computer(
        &self,
        home: HomeId,
        token: &str,
    ) -> Result<(), TaskError> {
        let keys = self.me.as_ref().ok_or(TaskError::Stopped)?.keys.clone();
        let request = PutDesktopRequest {
            grant: self.cloud_grant(&keys).await?,
        };
        let path = format!("/homes/{home}/desktop");
        let made = self.while_signup_pending(|| {
            self.bot.put::<_, HomeStatus>(&path, &request, Some(token))
        });
        let status = made.await?;
        // The user is new at lexe.cloud, so the old one's token is no good.
        self.lock().cloud_token = None;
        if let Some(deleted) = status.deleted {
            self.update_account(|account| {
                account.state.deleted_desktops.insert(home, deleted);
                account.state.disks.remove(&home);
            });
        }
        Ok(())
    }

    /// Waits until the desktop's host is ready to be provisioned, for a
    /// wake asked for at `woke_at`, until `until`, in unix milliseconds. A
    /// state this version doesn't know, as a later lexe.cloud may add, is
    /// not ready. `booting` is whether the wake's answer said its host
    /// boots. A host not ready by [`Self::PLACEMENT_EARLY`] after the wake
    /// is one that boots too, so `step` shows [`WakeStep::Booting`] from the
    /// read that finds it so.
    ///
    /// `woke` is whether the wake woke the desktop, and a read that finds
    /// it waking or awake shows it was woken since. Once it was, no host
    /// follows a read that finds it asleep, going to sleep or deleted, so
    /// that read ends the wait. A desktop asleep then says why lexe.cloud
    /// gave up on the wake, if it did. lexe.cloud clears that reason as a
    /// wake places the desktop, so a reason read once it was woken is never
    /// an earlier wake's. A wake that found it going to sleep placed nothing,
    /// so its reads ignore a reason, and wake it again once it is asleep.
    async fn placed(
        &self,
        woke_at: u64,
        until: u64,
        mut woke: bool,
        mut booting: bool,
        step: impl Fn(WakeStep),
    ) -> Result<Placed, TaskError> {
        let early_until = woke_at + Self::PLACEMENT_EARLY.as_millis() as u64;
        let unknown = loop {
            self.check_current()?;
            let Some(desktop) = self.read_desktop().await? else {
                return Ok(Placed::Slept);
            };
            let now = self.platform.now_ms();
            match desktop.state {
                DesktopState::ComingSoon =>
                    return Err(TaskError::other("No server can run Cloud yet")),
                _ if desktop.asleep() && woke =>
                    return Ok(match (desktop.wake_failure, booting) {
                        (Some(failure), _) => Placed::GaveUp(failure),
                        (None, true) => Placed::Unbooted,
                        (None, false) => Placed::Slept,
                    }),
                DesktopState::Asleep => return Ok(Placed::Unwoken),
                DesktopState::Waking | DesktopState::Awake => {
                    let ready = desktop.placement.filter(|p| p.host_ready);
                    if let Some(placement) = ready {
                        return Ok(Placed::Ready(PlacedDesktop {
                            instance_id: desktop.instance_id,
                            data_disk_id: desktop.data_disk_id,
                            placement,
                        }));
                    }
                    woke = true;
                    if now >= early_until && !booting {
                        booting = true;
                        step(WakeStep::Booting);
                    }
                }
                DesktopState::Sleeping | DesktopState::Unknown => (),
            }
            if now >= until {
                break desktop.state == DesktopState::Unknown;
            }
            let poll = match booting || now >= early_until {
                true => Self::PLACEMENT_POLL,
                false => Self::PLACEMENT_POLL_EARLY,
            };
            self.platform.sleep(poll).await;
        };
        if unknown {
            return Err(TaskError::other(
                "This version of lexe.bot can't read Cloud's state from \
                 lexe.cloud. Update lexe.bot.",
            ));
        }
        Err(TaskError::other("Cloud's server took too long to start"))
    }

    /// Verifies `home`'s host, whose attestation lexe.cloud relays at
    /// `path`, for `nonce`, against the pinned release log.
    async fn verify_host(
        &self,
        home: HomeId,
        path: &str,
        nonce: Nonce,
    ) -> Result<Attested, TaskError> {
        let relayed = self.relayed_attestation(path, nonce).await?;
        self.time_wake(home, |t| &mut t.attestation_ms);
        let host = Host::CloudHome;
        let attested = self
            .verify_attestation(relayed, nonce, host, Expect::AnyHost)
            .await?;
        self.time_wake(home, |t| &mut t.verified_ms);
        Ok(attested)
    }

    /// Verifies the host whose attestation lexe.cloud relays at `path`, for
    /// `nonce`, as [`Self::verify_attestation`] does.
    pub(super) async fn verify_relayed(
        &self,
        path: &str,
        nonce: Nonce,
        host: Host,
        expect: Expect,
    ) -> Result<Attested, TaskError> {
        let relayed = self.relayed_attestation(path, nonce).await?;
        self.verify_attestation(relayed, nonce, host, expect).await
    }

    /// The attestation that lexe.cloud relays at `path`, for `nonce`.
    async fn relayed_attestation(
        &self,
        path: &str,
        nonce: Nonce,
    ) -> Result<RelayedAttestation, TaskError> {
        let token = self.cloud_token().await?;
        let request = AttestRequest { nonce };
        let posted = self
            .cloud
            .post::<_, RelayedAttestation>(path, &request, Some(&token))
            .await;
        let relayed = match posted {
            // A lexe.cloud before the POST takes the nonce in a GET's query.
            Err(ApiError::Refused {
                status: Some(405), ..
            }) => {
                let nonce_hex = lexe_hex::hex::encode(nonce.as_slice());
                let path = format!("{path}?nonce={nonce_hex}");
                self.cloud.get(&path, Some(&token)).await?
            }
            relayed => relayed?,
        };
        Ok(relayed)
    }

    /// Verifies `relayed`, a host's attestation for fresh `nonce`, against
    /// the pinned release log; on a dev stack, which pins none, its fake
    /// evidence's binding alone. Keeps what the check of `host` found.
    async fn verify_attestation(
        &self,
        relayed: RelayedAttestation,
        nonce: Nonce,
        host: Host,
        expect: Expect,
    ) -> Result<Attested, TaskError> {
        let checked =
            self.check_attestation(relayed, nonce, host, expect).await;
        // Only the checks fail as `Other`, not the device's storage.
        if let Err(TaskError::Other(error)) = &checked {
            self.check_failed(host, error).await;
        }
        checked
    }

    /// Verifies `relayed` as [`Self::verify_attestation`] says, and keeps
    /// what a check that passed found.
    async fn check_attestation(
        &self,
        relayed: RelayedAttestation,
        nonce: Nonce,
        host: Host,
        expect: Expect,
    ) -> Result<Attested, TaskError> {
        let tls_cert =
            Sha256Digest::new(sha256::digest(&relayed.tls_cert).to_array());
        let doc = &relayed.doc;
        let untrusted = |e: lexe_cloud_attest::VerifyError| {
            let host = host.name();
            TaskError::other(&format!("{host} failed a check: {e}"))
        };

        let trusted = match (&self.config.release_log, relayed.policy) {
            // Only a dev stack's hosts have fake evidence, which proves
            // nothing but the binding.
            (None, _) if self.config.environment == Environment::Dev => {
                lexe_cloud_attest::check_binding(doc, &nonce, &tls_cert)
                    .map_err(untrusted)?;
                self.check_passed(host, None).await;
                TargetPolicy::Fake
            }
            (None, _) =>
                return Err(TaskError::other("No release log is pinned")),
            (
                Some(pinned),
                TrustPolicy::Log {
                    proof, revocations, ..
                },
            ) => {
                // The floor the config pins, raised by what this device saw.
                let mut policy = pinned.clone();
                let stored = self.floor(pinned).await?;
                policy.floor = match (pinned.floor.clone(), stored) {
                    (Some(pinned), Some(stored)) => Some(Floor {
                        tree_size: pinned.tree_size.max(stored.tree_size),
                        version: pinned.version.max(stored.version),
                    }),
                    (pinned, stored) => pinned.or(stored),
                };
                let collateral = relayed.collateral.ok_or_else(|| {
                    TaskError::other("The relay sent no collateral")
                })?;
                let release_policy = ReleasePolicy::Logged {
                    policy: &policy,
                    proof: &proof,
                    revocations: &revocations,
                };
                let now =
                    UNIX_EPOCH + Duration::from_millis(self.platform.now_ms());
                let verified = lexe_cloud_attest::verify(
                    doc,
                    &nonce,
                    &tls_cert,
                    release_policy,
                    expect,
                    &collateral,
                    now,
                )
                .map_err(untrusted)?;
                if let Some(floor) = &verified.floor {
                    self.set_floor(pinned, floor).await?;
                }
                self.check_passed(host, Some(Proof::of(&verified))).await;
                TargetPolicy::Log(pinned.clone())
            }
            (Some(_), _) => {
                let error = "The relay proved no release from the log";
                return Err(TaskError::other(error));
            }
        };

        let cert = Certificate::from_der(&relayed.tls_cert).map_err(|e| {
            TaskError::other(&format!("A malformed certificate: {e}"))
        })?;
        let spki = cert.tbs_certificate().subject_public_key_info();
        let host_pk = spki.subject_public_key.raw_bytes().to_vec();
        Ok(Attested {
            nonce,
            host_pk,
            vm: doc.evidence.vm(),
            trusted,
        })
    }

    /// Asks the host that `request` names, through the relay, for the key to
    /// seal its provisioning to, signed for `request`'s nonce.
    async fn provision_key(
        &self,
        request: &ProvisionKeyRequest,
    ) -> Result<ProvisionKeyResponse, TaskError> {
        let token = self.cloud_token().await?;
        let path = format!("/relay/{}/provision/key", request.instance_id);
        let key = self.cloud.post(&path, request, Some(&token)).await?;
        Ok(key)
    }

    /// Gives the attested host the cloud home's host secret, sealed to the
    /// `key` it gave for `key_request`, which its attested key must have
    /// signed, and has it run `lexebot` with its config.
    async fn provision(
        &self,
        home: HomeId,
        key_request: &ProvisionKeyRequest,
        key: ProvisionKeyResponse,
        attested: &Attested,
    ) -> Result<(), TaskError> {
        // A blank disk where this device saw one opened before is not a new
        // home but a missing one.
        let disk = Self::disk_key(key_request.data_disk_id);
        let knows_disk = self.platform.load(disk).await?.is_some();
        if knows_disk && key.data_disk == DataDiskState::Blank {
            let error = "Cloud's server found only a blank disk, so Cloud's \
                         disk is missing";
            return Err(TaskError::other(error));
        }

        let service = self.home_service(home)?;
        let sealed = self.with_keys(|keys| {
            let mut request = ProvisionRequest::new(
                key_request.container_id,
                key_request.instance_id,
                key_request.data_disk_id,
                &keys.root,
            );
            // A disk is formatted only for a home whose disk this device
            // never saw open, if the host finds it blank or not yet there;
            // sealing adds the host's finding one with data.
            request.expect_existing = knows_disk;
            request.service = Some(service);
            request.wait = ProvisionWait::Claimed;
            key.seal(
                &mut SysRng::new(),
                key_request,
                &attested.host_pk,
                request,
            )
            .map_err(|e| {
                TaskError::other(&format!("Not sealing to the host: {e}"))
            })
        })??;
        let token = self.cloud_token().await?;
        let path = format!("/relay/{}/provision", key_request.instance_id);
        self.cloud
            .post::<_, serde_json::Value>(&path, &sealed, Some(&token))
            .await?;
        Ok(())
    }

    /// Whether desktop `instance`'s host has `tenant` provisioned, and not
    /// failed, as the relay says.
    async fn provisioned(
        &self,
        instance: InstanceId,
        tenant: ContainerId,
    ) -> bool {
        let status = self.tenant(instance).await;
        status.is_ok_and(|status| {
            status.tenant_id == tenant
                && matches!(
                    status.state,
                    TenantState::WaitingForDisk
                        | TenantState::Starting
                        | TenantState::Running
                )
        })
    }

    /// Follows `home`'s tenant, provisioned to wait only for its claim,
    /// until its disk is open, when this device knows the disk; or until it
    /// fails, which the home shows. Ends, knowing nothing more, when the
    /// home sleeps, another follower takes over, the session ends, or past
    /// [`Self::FOLLOW_BOUND`].
    fn follow_tenant(
        &self,
        home: HomeId,
        instance: InstanceId,
        tenant: ContainerId,
        disk: DataDiskId,
    ) {
        let token = Arc::new(());
        self.lock().following.insert(home, token.clone());
        self.show_waking(home);
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            let polls =
                Self::FOLLOW_BOUND.as_millis() / Self::FOLLOW_POLL.as_millis();
            for _ in 0..polls {
                ctx.platform.sleep(Self::FOLLOW_POLL).await;
                let ours = ctx.lock().following.get(&home).cloned();
                if !ours.is_some_and(|ours| Arc::ptr_eq(&ours, &token)) {
                    return;
                }
                let state = match ctx.tenant(instance).await {
                    Ok(status) if status.tenant_id == tenant => status.state,
                    // Slept, or another's since.
                    Ok(_) | Err(TaskError::Api(ApiError::Refused { .. })) =>
                        break,
                    Err(_) => continue,
                };
                match state {
                    // A state a later hostd adds isn't known to be open.
                    TenantState::WaitingForDisk
                    | TenantState::Starting
                    | TenantState::Unknown => continue,
                    TenantState::Running => {
                        let mark = Self::disk_key(disk);
                        let stored =
                            ctx.write(|p| p.store(mark, Some(vec![1])));
                        match stored.await {
                            // A check that ran before the disk opened found
                            // it never opened; the deposit may be left now.
                            Ok(()) => ctx.saw_disk_open(),
                            Err(e) => ctx.error(e),
                        }
                    }
                    TenantState::Failed { message } => {
                        let error = ErrorView::start_failed(&message);
                        ctx.fail_start(home, error);
                    }
                }
                break;
            }
            let mut shared = ctx.lock();
            let ours = shared.following.get(&home);
            if ours.is_some_and(|ours| Arc::ptr_eq(ours, &token)) {
                shared.following.remove(&home);
                drop(shared);
                ctx.show_waking(home);
            }
        }));
    }

    /// The tenant of desktop `instance` on its host, through the relay. The
    /// relay's word alone, unlike all else it relays: a lying relay can make
    /// a home look failed, keep this device from knowing its disk, or keep a
    /// wake from provisioning, but what this decides is only what the device
    /// remembers and shows, and whether it seals anything, never what.
    async fn tenant(
        &self,
        instance: InstanceId,
    ) -> Result<TenantStatus, TaskError> {
        let token = self.cloud_token().await?;
        let path = format!("/relay/{instance}/tenant");
        let status = self.cloud.get::<TenantStatus>(&path, Some(&token));
        Ok(status.await?)
    }

    /// Where this device marks that it saw `disk` open.
    pub(super) fn disk_key(disk: DataDiskId) -> String {
        format!("cloud-disk:{disk}")
    }

    /// Shows that `home`'s start failed, and why, until a wake or its
    /// session opens: nothing else that it shows replaces that.
    pub(super) fn fail_start(&self, home: HomeId, error: ErrorView) {
        self.lock().failed_starts.insert(home);
        self.set_home_state(home, HomeState::Failed { error });
        self.report_wake(home);
    }

    /// Times `step` of `home`'s wake, in milliseconds from its start, unless
    /// it was timed already or the wake was reported.
    pub(super) fn time_wake(
        &self,
        home: HomeId,
        step: fn(&mut WakeTimings) -> &mut Option<u32>,
    ) {
        let now = self.platform.now_ms();
        let mut shared = self.lock();
        let Some((began, timings)) = shared.timed_wakes.get_mut(&home) else {
            return;
        };
        let ms = u32::try_from(now.saturating_sub(*began)).ok();
        let step = step(timings);
        if step.is_none() {
            *step = ms.filter(|&ms| ms < StartTimings::MAX_MS);
        }
    }

    /// Times the open of `home`'s session, and reports its wake
    /// [`Self::FIRST_DELTA_WAIT`] after, unless the session's first delta
    /// reported it first or another wake began meanwhile.
    pub(super) fn time_open(&self, home: HomeId) {
        self.time_wake(home, |t| &mut t.opened_ms);
        if !self.lock().timed_wakes.contains_key(&home) {
            return;
        }
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            ctx.platform.sleep(Self::FIRST_DELTA_WAIT).await;
            let opened = |(_, t): &(u64, WakeTimings)| t.opened_ms.is_some();
            if ctx.lock().timed_wakes.get(&home).is_some_and(opened) {
                ctx.report_wake(home);
            }
        }));
    }

    /// Reports `home`'s wake to lexe.bot, once, for its log. A failed report
    /// is dropped.
    pub(super) fn report_wake(&self, home: HomeId) {
        let Some((_, timings)) = self.lock().timed_wakes.remove(&home) else {
            return;
        };
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            let Ok(token) = ctx.token().await else {
                return;
            };
            let path = format!("/homes/{home}/wake/timings");
            let posted =
                ctx.bot.post::<_, Empty>(&path, &timings, Some(&token));
            let _ = posted.await;
        }));
    }

    /// The cloud home's desktop, or `None` if lexe.cloud has none, as once
    /// it is deleted.
    pub(super) async fn read_desktop(
        &self,
    ) -> Result<Option<Desktop>, TaskError> {
        let token = self.cloud_token().await?;
        match self.cloud.get::<Desktop>("/desktop", Some(&token)).await {
            Err(ApiError::Refused {
                status: Some(404), ..
            }) => Ok(None),
            desktop => Ok(Some(desktop?)),
        }
    }

    // --- Helpers --- //

    /// The `lexe-bot` service that hostd runs for cloud home `home`, with
    /// its config: what provisioning seals, and a deposit.
    pub(super) fn home_service(
        &self,
        home: HomeId,
    ) -> Result<ContainerService, TaskError> {
        let account = self.lock().account.clone().ok_or(TaskError::Stopped)?;
        // Only dev's backend serves fakes of the providers.
        let backend_url = &self.config.backend_url;
        let connect_url = (self.config.environment == Environment::Dev)
            .then(|| format!("{backend_url}/v1/fake/connect"));
        let config = self.with_keys(|keys| HomeConfig {
            config_version: HomeConfig::VERSION,
            backend_url: backend_url.clone(),
            // Its host's image names its provider.
            provider_url: None,
            home,
            account: account.number,
            account_pk: *keys.account.public_key(),
            connect_url,
        })?;
        ContainerService::new(Self::SERVICE.to_owned(), config.service_config())
            .map_err(|e| TaskError::other(&e.to_string()))
    }

    /// lexe.cloud's bearer token for the user key.
    pub(super) async fn cloud_token(&self) -> Result<String, TaskError> {
        let now = self.now_secs();
        let cached = self
            .lock()
            .cloud_token
            .as_ref()
            .filter(|t| fresh(t, now))
            .map(|token| token.token.clone());
        if let Some(token) = cached {
            return Ok(token);
        }
        let signed = self.with_keys(|keys| {
            let user_key = keys.root.derive_user_key_pair();
            let payload = SignedPayload::Auth(AuthRequest {
                user_pk: UserPk::from(*user_key.public_key()),
                issued_at: now,
                lifetime_secs: AuthRequest::MAX_LIFETIME_SECS,
            });
            SignedRequest::sign_for(&user_key, &payload, &self.cloud_site)
        })?;
        let response = self
            .cloud
            .post::<_, AuthResponse>("/auth", &signed, None)
            .await?;
        let token = response.token.clone();
        self.lock().cloud_token = Some(Token {
            token: response.token,
            expires_at: response.expires_at,
        });
        Ok(token)
    }

    /// The newest release this device accepted from `log`, so that its
    /// trust never rolls back.
    async fn floor(&self, log: &LogPolicy) -> Result<Option<Floor>, TaskError> {
        let floor = self.platform.load(floor_key(log)).await?;
        Ok(floor.and_then(|json| serde_json::from_slice(&json).ok()))
    }

    async fn set_floor(
        &self,
        log: &LogPolicy,
        floor: &Floor,
    ) -> Result<(), TaskError> {
        let json = serde_json::to_vec(floor).expect("A floor serializes");
        self.write(|p| p.store(floor_key(log), Some(json))).await
    }

    /// Sets how `home` shows.
    pub(super) fn set_home_state(&self, home: HomeId, state: HomeState) {
        self.update_account(|account| {
            account.state.set_home_state(home, state);
        });
    }

    /// Ok while the attempt or the unlock `epoch` names is the latest.
    pub(super) fn check_epoch(&self, epoch: u64) -> Result<(), TaskError> {
        match self.lock().epoch == epoch {
            true => Ok(()),
            false => Err(TaskError::Stopped),
        }
    }

    /// Ok while this task's account is the unlocked one, of a client that
    /// is still there.
    pub(super) fn check_current(&self) -> Result<(), TaskError> {
        let me = self.me.as_ref().ok_or(TaskError::Stopped)?;
        if self.client.strong_count() == 0 {
            return Err(TaskError::Stopped);
        }
        self.check_epoch(me.epoch)
    }
}

/// Where the device keeps its floor in `log`: each log, named by its origin
/// and key, has its own.
fn floor_key(log: &LogPolicy) -> String {
    format!("release-floor:{}:{}", log.log_name, log.log_key)
}
