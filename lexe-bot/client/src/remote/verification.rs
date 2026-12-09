//! What this device keeps of its checks of the hosts, and of the cloud
//! home's report of its checkers, as [`crate::verification`] says.

use crate::{
    remote::Ctx,
    verification::{EnclaveChecks, Host, HostChecks, Proof},
    view::ErrorView,
};

impl Ctx {
    /// The checks this device kept of `host`.
    pub(super) async fn kept_checks(&self, host: Host) -> HostChecks {
        let kept = self.platform.load(host.key().to_owned()).await;
        let kept = kept.ok().flatten().unwrap_or_default();
        HostChecks::kept(&kept)
    }

    /// Keeps that a check of `host` passed now, proving `proof`.
    pub(super) async fn check_passed(&self, host: Host, proof: Option<Proof>) {
        self.keep_checks(host, |checks, now| checks.pass(now, proof))
            .await;
    }

    /// Keeps that a check of `host` failed now with `error`.
    pub(super) async fn check_failed(&self, host: Host, error: &ErrorView) {
        self.keep_checks(host, |checks, now| checks.fail(now, error))
            .await;
    }

    /// Changes the account's checks of `host` at the time now, and keeps
    /// them before they show. They only show, so the check goes on if
    /// keeping them fails.
    async fn keep_checks(
        &self,
        host: Host,
        change: impl FnOnce(&mut HostChecks, u64),
    ) {
        let now = self.platform.now_ms();
        let checks = self.read_account(|account| {
            account.state.verification.checks(host).clone()
        });
        let Ok(mut checks) = checks else { return };
        change(&mut checks, now);
        let _ = self.keep_json(host.key(), Some(&checks)).await;
        self.update_account(|account| {
            account.state.verification.set_checks(host, checks);
        });
    }

    /// The cloud home's report of its checkers that this device kept.
    pub(super) async fn kept_enclave_checks(&self) -> Option<EnclaveChecks> {
        let kept = self.platform.load(EnclaveChecks::KEY.to_owned()).await;
        EnclaveChecks::kept(&kept.ok().flatten()?)
    }

    /// Shows `checks`, the cloud home's report of its checkers, and keeps
    /// it in a task of its own.
    pub(super) fn keep_enclave_checks(&self, checks: EnclaveChecks) {
        self.update_account(|account| {
            account.state.verification.enclaves = Some(checks);
        });
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            // The account's report, as a later one may have replaced it.
            let checks = ctx.read_account(|account| {
                account.state.verification.enclaves.clone()
            });
            if let Ok(Some(checks)) = checks {
                let _ = ctx.keep_json(EnclaveChecks::KEY, Some(&checks)).await;
            }
        }));
    }
}
