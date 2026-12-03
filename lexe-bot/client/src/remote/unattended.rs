//! Unattended wakes: this device leaves the cloud home's host secret with
//! lexe.cloud's key service, sealed to a key host it verified, so that
//! lexe.bot's backend may have lexe.cloud wake the cloud home with nobody
//! present, as its routines need; and it takes it back once the user no
//! longer wants that (`lexe_cloud_core::key_service`).
//!
//! A deposit is the key host's that holds it. The log pins that host by its
//! certificate key, new at every start of its hostd, so that every device of
//! the account sees where the copy is and until when; what a key host signs
//! about the deposit counts only from that key. When lexe.cloud rolls its
//! key hosts, the old one hands what it holds off to the new one, and signs
//! a link to it: a device that follows the links from the pin to the key
//! host offered now moves the pin there. A copy on a key host that went
//! with no handoff is an earlier copy, which nobody can withdraw and which
//! lasts until it expires.
//!
//! A device checks when it connects to the cloud home, when the wish turns
//! on or off, and at most once a day otherwise, each time in a task of its
//! own, so that nothing waits for it. A check that fails shows only in the
//! settings, and is tried again at the next.

use std::time::Duration;

use lexe_bot_core::{
    api::HomeConfig,
    log::{Body, Deposit as DepositRecord, HeldDeposit, HomeKind, KeyHost},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    attest::Nonce,
    key_service::{
        self, CertKey, Deposit, DepositKeyRequest, DepositKeyResponse,
        DepositResponse, DepositState, Handoffs, RecordsRequest,
        RecordsResponse,
    },
    keys::UserPk,
    measure::Sha256Digest,
};
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};

use crate::{
    account::Working,
    remote::{
        Ctx, KeptError, TaskError,
        cloud::{Attested, Desktop},
    },
    view::AccountDeletion,
};

/// What this device keeps of its last check.
#[derive(Default, Serialize, Deserialize)]
struct LastCheck {
    /// When it ended, in unix seconds.
    at: u64,
    failed: Option<KeptError>,
}

impl Ctx {
    /// How often a device checks the deposit when nothing else has it check.
    const DEPOSIT_CHECK_EVERY: Duration = match cfg!(test) {
        true => Duration::from_secs(1),
        false => Duration::from_secs(24 * 60 * 60),
    };
    /// How often a device looks whether a check is due, and moves on the
    /// time that the deposits' expiry is judged by.
    const DEPOSIT_WATCH: Duration = match cfg!(test) {
        true => Duration::from_millis(100),
        false => Duration::from_secs(60 * 60),
    };
    pub(super) const LAST_CHECK: &str = "unattended-check";
    /// How long a deletion waits for the deposit to be taken back, and how
    /// often it looks.
    const WITHDRAW_WAIT: Duration = Duration::from_secs(30);
    const WITHDRAW_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_millis(250),
    };

    /// Checks the cloud home's deposit in a task of its own; or, if a check
    /// runs already, once more after it, as it may have read too early.
    pub(super) fn keep_deposit(&self) {
        let now = self.now_secs();
        let started =
            self.update_account(|account| account.state.deposit_check.ask(now));
        if started == Some(true) {
            self.run_deposit_checks();
        }
    }

    /// Notes that this device saw the cloud home's disk open, and checks
    /// the deposit, which it may leave now.
    pub(super) fn saw_disk_open(&self) {
        let now = self.now_secs();
        let started = self.update_account(|account| {
            let check = &mut account.state.deposit_check;
            check.opened = Some(true);
            check.ask(now)
        });
        if started == Some(true) {
            self.run_deposit_checks();
        }
    }

    /// Runs the check that [`DepositCheck::ask`] started, and each asked for
    /// meanwhile, in a task of their own.
    ///
    /// [`DepositCheck::ask`]: crate::account::DepositCheck::ask
    pub(super) fn run_deposit_checks(&self) {
        let ctx = self.clone();
        self.spawn_task(Box::pin(
            async move { while ctx.check_deposit().await {} },
        ));
    }

    /// Checks the deposit once a day while the account is unlocked, and
    /// shows what the last check found.
    pub(super) async fn watch_deposit(&self) {
        let last = self.load_json::<LastCheck>(Self::LAST_CHECK).await;
        let last = last.ok().flatten().unwrap_or_default();
        self.update_account(|account| {
            account.state.deposit_check.failed =
                last.failed.as_ref().map(KeptError::view);
        });
        let mut checked_at = last.at;
        while self.check_current().is_ok() {
            let now = self.now_secs();
            let every = Self::DEPOSIT_CHECK_EVERY.as_secs();
            if now >= checked_at.saturating_add(every) {
                self.keep_deposit();
                checked_at = now;
            } else {
                self.judge_expiry(now);
            }
            self.platform.sleep(Self::DEPOSIT_WATCH).await;
        }
    }

    /// Moves on the time that the deposits' expiry is judged by to `now`,
    /// if a copy expired since.
    fn judge_expiry(&self, now: u64) {
        let expired = self.read_account(|account| {
            let then = account.state.deposit_check.now;
            let deposits = account.state.model.deposits().iter();
            let mut held = deposits.filter_map(|deposit| deposit.held.as_ref());
            held.any(|held| {
                then < held.expires_at_secs && held.expires_at_secs <= now
            })
        });
        if expired.is_ok_and(|expired| expired) {
            self.update_account(|account| {
                account.state.deposit_check.now = now;
            });
        }
    }

    /// One check: shows what it found, and keeps when it ended and whether
    /// it failed. Returns whether another was asked for meanwhile.
    async fn check_deposit(&self) -> bool {
        let failed = match self.try_check_deposit().await {
            Ok(()) => None,
            Err(TaskError::Stopped) => return false,
            Err(e) => Some(e.view()),
        };
        if self.check_current().is_err() {
            return false;
        }
        let at = self.now_secs();
        let last = LastCheck {
            at,
            failed: failed.as_ref().map(KeptError::of),
        };
        let _ = self.keep_json(Self::LAST_CHECK, Some(&last)).await;
        let again = self.update_account(|account| {
            let check = &mut account.state.deposit_check;
            check.now = at;
            check.failed = failed;
            let again = check.working == Some(Working::Again);
            check.working = again.then_some(Working::Once);
            again
        });
        again == Some(true)
    }

    /// Takes the deposit back from the key host that holds it, as the
    /// account is deleted: lexe.cloud deletes the account's user, but leaves
    /// the deposit with its key host until it expires. A check after any
    /// under way does it, as an account being deleted wants no deposit, and
    /// this waits for it, [`Self::WITHDRAW_WAIT`] at most.
    pub(super) async fn withdraw_deposit(&self) -> Result<(), TaskError> {
        self.keep_deposit();
        let mut waited = Duration::ZERO;
        while waited < Self::WITHDRAW_WAIT {
            let idle = self.read_account(|account| {
                account.state.deposit_check.working.is_none()
            })?;
            if idle {
                break;
            }
            self.platform.sleep(Self::WITHDRAW_POLL).await;
            waited += Self::WITHDRAW_POLL;
        }
        Ok(())
    }

    /// Leaves the deposit, as `/app` and lexe.cloud's CLI do, if the user
    /// wants unattended wakes and the key host offered now holds no copy
    /// of ours, or one past half its life or of another config, unless a
    /// later build laid that config out; or takes it back if the user
    /// doesn't, or the account is being deleted.
    async fn try_check_deposit(&self) -> Result<(), TaskError> {
        let now = self.now_secs();
        let (wish, home, pin) = self.read_account(|account| {
            let state = &account.state;
            let home = state.model.homes().find(|home| {
                *home.home_kind == HomeKind::Cloud && !home.retired
            });
            // A check's own record counts before the log takes it, or each
            // check until then would leave the deposit again.
            let deposits = state.deposits();
            let pin = deposits.into_iter().rev().find(|deposit| {
                deposit
                    .held
                    .as_ref()
                    .is_some_and(|h| h.expires_at_secs > now)
            });
            let deleting =
                matches!(account.deletion, Some(AccountDeletion::Deleting));
            let wish = state.unattended() && !deleting;
            (wish, home.map(|h| h.home), pin.cloned())
        })?;
        let Some(home) = home else { return Ok(()) };
        if !wish && pin.is_none() {
            return Ok(());
        }

        // Only a device that saw the cloud home's disk open deposits, as
        // only then does the disk hold what a release must find.
        let token = self.cloud_token().await?;
        let desktop = self.cloud.get::<Desktop>("/desktop", Some(&token));
        let desktop = desktop.await?;
        if wish {
            let disk = Self::disk_key(desktop.data_disk_id);
            let opened = self.platform.load(disk).await?.is_some();
            self.update_account(|account| {
                account.state.deposit_check.opened = Some(opened);
            });
            if !opened {
                return Ok(());
            }
        }

        let nonce = Nonce::new(SysRng::new().gen_bytes());
        let attested = self
            .verify_relayed("/keys/attest", nonce, "lexe.cloud's key host")
            .await?;
        let here = KeyHost {
            cert_key: attested.host_pk.clone(),
            vm: attested.vm,
        };
        self.update_account(|account| {
            account.state.deposit_check.offered = Some(here.cert_key.clone());
        });
        // A pin on another key host moves here if that host handed off to
        // this one. Otherwise it is an earlier copy now, unless that is a
        // later hostd on the same VM, whose start dropped it.
        let pin = match pin {
            Some(pin) if pin.key_host.cert_key != here.cert_key => {
                let moved =
                    self.handed_off(&token, &pin.key_host, &here).await?;
                let vm = pin.key_host.vm;
                if moved || (vm.is_some() && vm == here.vm) {
                    self.record_deposit(pin.key_host, None)?;
                }
                if moved {
                    self.record_deposit(here.clone(), pin.held.clone())?;
                }
                moved.then(|| DepositRecord {
                    key_host: here.clone(),
                    held: pin.held,
                })
            }
            pin => pin,
        };

        // What the key host holds counts as this account's copy only from
        // the pinned key.
        let user_key =
            self.with_keys(|keys| keys.root.derive_user_key_pair())?;
        let request = RecordsRequest::sign(&user_key, attested.nonce);
        let records = self
            .cloud
            .post::<_, RecordsResponse>("/keys/records", &request, Some(&token))
            .await?
            .check(&request, &attested.host_pk)
            .map_err(|e| helpers::failed_check("its records", e))?;
        let held = pin.as_ref().and(records.deposit);
        if pin.is_some() && held.is_none() {
            self.record_deposit(here.clone(), None)?;
        }

        if !wish {
            if held.is_some() {
                self.leave(&token, &attested, None).await?;
                self.record_deposit(here, None)?;
            }
            return Ok(());
        }
        // This build would replace a later build's config with one of an
        // older layout, so a later build's deposit stays while the key host
        // holds it.
        let pinned = pin.and_then(|pin| pin.held);
        let later = pinned
            .as_ref()
            .is_some_and(|p| p.config_version > HomeConfig::VERSION);
        if later && held.is_some() {
            return Ok(());
        }
        let service = self.home_service(home)?;
        let config = serde_json::to_vec(service.config()).expect("JSON");
        let config_digest =
            Sha256Digest::new(sha256::digest(&config).to_array());
        let kept = pinned.filter(|kept| {
            kept.config_digest == config_digest
                && kept.instance_id == desktop.instance_id
                && kept.data_disk_id == desktop.data_disk_id
        });
        let due = match (kept, held) {
            (Some(_), Some(held)) => {
                let life = held.expires_at.saturating_sub(held.deposited_at);
                let half = life / 2;
                now >= held.expires_at.saturating_sub(half)
            }
            _ => true,
        };
        if !due {
            return Ok(());
        }

        let deposit = self.with_keys(|keys| Deposit {
            instance_id: desktop.instance_id,
            data_disk_id: desktop.data_disk_id,
            host_secret: keys.root.derive_host_secret(),
            service: Some(service),
        })?;
        let state = self.leave(&token, &attested, Some(&deposit)).await?;
        drop(deposit);
        let state = state.ok_or_else(|| {
            TaskError::other("lexe.cloud's key host holds no deposit")
        })?;
        let held = HeldDeposit {
            instance_id: state.instance_id,
            data_disk_id: state.data_disk_id,
            config_digest,
            config_version: HomeConfig::VERSION,
            deposited_at_secs: state.deposited_at,
            expires_at_secs: state.expires_at,
        };
        self.record_deposit(here, Some(held))
    }

    /// Whether the key host `pin` handed what it held off to `here`, by the
    /// links of the handoffs that led to `here`, which lexe.cloud gives and
    /// each old key host signed.
    async fn handed_off(
        &self,
        token: &str,
        pin: &KeyHost,
        here: &KeyHost,
    ) -> Result<bool, TaskError> {
        // A link names a key host by its certificate key and its VM.
        let pinned = CertKey::try_from_slice(&pin.cert_key);
        let (Ok(pinned), Some(vm)) = (pinned, here.vm) else {
            return Ok(false);
        };
        let handoffs = self
            .cloud
            .get::<Handoffs>("/keys/handoffs", Some(token))
            .await?;
        let reached = key_service::follow(&pinned, &handoffs.links);
        Ok(reached.is_some_and(|to| {
            to.cert_key.as_slice() == here.cert_key && to.vm == vm
        }))
    }

    /// Leaves `deposit` with the verified key host, or with `None` withdraws
    /// the owner's there. Returns what it then holds, as it signed it.
    async fn leave(
        &self,
        token: &str,
        attested: &Attested,
        deposit: Option<&Deposit>,
    ) -> Result<Option<DepositState>, TaskError> {
        let user_key =
            self.with_keys(|keys| keys.root.derive_user_key_pair())?;
        let request = DepositKeyRequest {
            owner: UserPk::from(*user_key.public_key()),
            nonce: attested.nonce,
        };
        let key = self
            .cloud
            .post::<_, DepositKeyResponse>(
                "/keys/deposit/key",
                &request,
                Some(token),
            )
            .await?;
        let host_pk = &attested.host_pk;
        let sealed = key
            .seal(
                &mut SysRng::new(),
                &request,
                host_pk,
                &attested.trusted,
                &user_key,
                deposit,
            )
            .map_err(|e| helpers::failed_check("its deposit key", e))?;
        let answer = self
            .cloud
            .post::<_, DepositResponse>("/keys/deposit", &sealed, Some(token))
            .await?;
        key.check_answer(&request, host_pk, &answer, deposit)
            .map_err(|e| helpers::failed_check("its answer", e))
    }

    /// Appends what the key host `key_host` holds of the deposit.
    fn record_deposit(
        &self,
        key_host: KeyHost,
        held: Option<HeldDeposit>,
    ) -> Result<(), TaskError> {
        let now = self.platform.now_ms();
        let body = Body::Deposit(DepositRecord { key_host, held });
        let written = self.update_account(|account| {
            account.state.write(now, body, &account.keys).map(|_| ())
        });
        written
            .ok_or(TaskError::Stopped)?
            .map_err(TaskError::Other)?;
        self.outbox_changed();
        Ok(())
    }
}

mod helpers {
    use super::*;

    /// lexe.cloud's key host failed a check of `what`, so nothing of the
    /// deposit was left or changed.
    pub(super) fn failed_check(
        what: &str,
        e: impl std::fmt::Display,
    ) -> TaskError {
        TaskError::other(&format!(
            "lexe.cloud's key host failed a check of {what}: {e}"
        ))
    }
}
