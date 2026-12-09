//! What this device keeps of its checks of the hosts, as
//! [`crate::verification`] says.

use crate::{
    remote::Ctx,
    verification::{Host, HostChecks, Proof},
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
}
