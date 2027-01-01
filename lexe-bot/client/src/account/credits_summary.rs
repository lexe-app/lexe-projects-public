//! The balance, refill and action shared by chat and Credits.

use lexe_bot_core::api::{
    AppleRenewal, MethodPick, PayMethod, PlanState, TrialState,
};

use super::{Credits, helpers};
use crate::{
    config::Pays,
    credit::{self, CREDIT_MICRO},
    view::{
        CreditsAction, CreditsPlan, CreditsPlanPrice, CreditsRefill,
        CreditsStanding, CreditsSummary, PlanStanding, WhyOut,
    },
};

impl Credits {
    pub(super) fn summary(
        &self,
        pays: Pays,
        why_out: Option<WhyOut>,
        plan_standing: Option<&PlanStanding>,
    ) -> CreditsSummary {
        let plan = self.summary_plan();
        let paid = self.plan.as_ref().filter(|_| self.plan_active());
        let allowance = paid.and_then(|plan| plan.allowance.as_ref());
        let weekly = allowance
            .map_or(0, |week| {
                helpers::allowance_left_micro(week, self.balance_micro)
            })
            .div_euclid(CREDIT_MICRO);
        let balance = self.balance_micro.div_euclid(CREDIT_MICRO);
        let owed = weekly.min(0).unsigned_abs() + balance.min(0).unsigned_abs();
        let free = self.free.as_ref();
        let daily_micro = free.map(|day| {
            credit::day_spendable(day.daily_micro, self.balance_micro)
        });
        let day_left = self
            .day_left_micro()
            .map(|left| credit::day_spendable(left, self.balance_micro));
        let other_micro = self.other_micro();
        let low = match (day_left, daily_micro) {
            (Some(left), Some(daily)) => credit::is_low(left, daily),
            _ => allowance
                .is_some_and(|week| credit::is_low(other_micro, week.micro)),
        };
        let standing = match why_out {
            Some(why) => CreditsStanding::Out { why },
            None if low => CreditsStanding::Low,
            None => CreditsStanding::Normal,
        };
        let whole = |micro: i64| (micro.max(0) / CREDIT_MICRO).unsigned_abs();
        let left = match day_left {
            Some(1..) => credit::helpers::free_credits(other_micro),
            _ => whole(other_micro),
        };
        let daily_credits = daily_micro.map(credit::helpers::free_credits);
        let refill = self.summary_refill(&plan, daily_credits);
        let pays = pays.given(&self.offer);
        let action = self.summary_action(pays, &plan, why_out);
        let plan_price = self.summary_plan_price(pays, plan_standing);
        let trial_waiting = free
            .filter(|day| day.trial.state == Some(TrialState::Waiting))
            .map(|day| credit::helpers::free_credits(day.trial.micro));
        CreditsSummary {
            left,
            refill,
            standing,
            action,
            plan,
            plan_price,
            plan_weekly_credits: whole(self.offer.allowance_micro),
            weekly_left: weekly.max(0).unsigned_abs(),
            saved: balance.max(0).unsigned_abs(),
            owed,
            daily_credits,
            trial_waiting,
            computer_spent: self.computer_spent(),
        }
    }

    /// A plan whose next payment continues it uses its own payment method.
    /// A new purchase uses the storefront, as Start and Restart do for
    /// absent, broken and ended plans. Unknown uses the recorded method.
    fn summary_plan_price(
        &self,
        pays: Pays,
        standing: Option<&PlanStanding>,
    ) -> Option<CreditsPlanPrice> {
        let held = match standing {
            None
            | Some(PlanStanding::Broken { .. } | PlanStanding::Ended { .. }) =>
                None,
            Some(
                PlanStanding::Active { .. }
                | PlanStanding::Due { .. }
                | PlanStanding::Retrying { .. }
                | PlanStanding::Unknown,
            ) => self.plan.as_ref(),
        };
        let apple = held.map_or(pays == Pays::ThroughApple, |plan| {
            plan.method == PayMethod::Apple
        });
        if apple {
            if pays != Pays::ThroughApple {
                return None;
            }
            let offer = self.offer.apple.as_ref()?;
            return (!offer.plan_product.is_empty()).then(|| {
                CreditsPlanPrice::AppStore {
                    product: offer.plan_product.clone(),
                }
            });
        }
        let cents = held
            .and_then(|plan| plan.due.as_ref())
            .map_or(self.offer.plan_cents, |due| due.cents);
        Some(CreditsPlanPrice::Usd {
            amount: credit::dollars(cents),
        })
    }

    fn summary_plan(&self) -> CreditsPlan {
        let Some(plan) = &self.plan else {
            return match self.free {
                Some(_) => CreditsPlan::Free,
                None => CreditsPlan::NoPlan,
            };
        };
        let at = plan.paid_until;
        let files_at = plan.breaks_at;
        match (plan.state, &plan.due) {
            (PlanState::Broken, _) => CreditsPlan::Broken { at },
            (PlanState::Unknown, _) => CreditsPlan::Unknown,
            (state, Some(due)) => CreditsPlan::PaymentDue {
                since: at,
                grace_until: due.grace_until,
                paused: state == PlanState::Lapsed,
                files_at,
                failed_price: due
                    .failure
                    .as_ref()
                    .map(|failure| credit::dollars(failure.cents)),
            },
            (_, None) if self.apple_retries() => CreditsPlan::AppleRetrying {
                since: at,
                files_at,
            },
            (PlanState::Active, None) => {
                let apple_renews = matches!(
                    plan.apple,
                    Some(AppleRenewal::Renews | AppleRenewal::Unknown)
                );
                if apple_renews || (plan.renews && self.plan_payer_ready()) {
                    CreditsPlan::Renews { at }
                } else if plan.method == PayMethod::Comp {
                    CreditsPlan::Complimentary {
                        until: at,
                        files_at,
                    }
                } else {
                    CreditsPlan::Ends { at, files_at }
                }
            }
            (PlanState::Lapsed, None) => CreditsPlan::Ended {
                at,
                files_at: files_at
                    .or(plan.comeback.map(|comeback| comeback.breaks_at)),
            },
        }
    }

    fn summary_refill(
        &self,
        plan: &CreditsPlan,
        daily_credits: Option<u64>,
    ) -> Option<CreditsRefill> {
        if self.due().is_some() || self.apple_retries() {
            return None;
        }
        if let (Some(day), Some(credits @ 1..)) = (&self.free, daily_credits) {
            return day.paused.is_none().then_some(CreditsRefill::Daily {
                credits,
                at: day.resets_at,
            });
        }
        let week = self.plan.as_ref()?.allowance.as_ref()?;
        // Access must last into the new week if the plan won't renew.
        let refills = match plan {
            CreditsPlan::Renews { .. } => true,
            CreditsPlan::Ends { at, .. }
            | CreditsPlan::Complimentary { until: at, .. } =>
                week.resets_at < *at,
            _ => false,
        };
        (refills && week.micro > 0)
            .then_some(CreditsRefill::Weekly { at: week.resets_at })
    }

    fn summary_action(
        &self,
        pays: Pays,
        plan: &CreditsPlan,
        why_out: Option<WhyOut>,
    ) -> CreditsAction {
        let offer = &self.offer;
        let (start, topup) = match pays {
            Pays::Here => (
                offer.plan_methods.iter().any(|method| {
                    matches!(method, PayMethod::Card | PayMethod::Wallet)
                }),
                offer.topup_methods.iter().any(|method| {
                    matches!(
                        method,
                        PayMethod::Card
                            | PayMethod::Wallet
                            | PayMethod::Invoice
                    )
                }),
            ),
            Pays::ThroughApple => (
                offer
                    .apple
                    .as_ref()
                    .is_some_and(|apple| !apple.plan_product.is_empty()),
                offer
                    .apple
                    .as_ref()
                    .is_some_and(|apple| !apple.packs.is_empty()),
            ),
            Pays::Elsewhere => (false, false),
        };
        match (plan, why_out) {
            (_, Some(WhyOut::Door)) => CreditsAction::AddEmail,
            (CreditsPlan::AppleRetrying { .. }, _) =>
                CreditsAction::ReviewPayment,
            (CreditsPlan::PaymentDue { .. }, _)
                if pays == Pays::Here && (start || self.plan_payer_ready()) =>
                CreditsAction::ReviewPayment,
            (CreditsPlan::PaymentDue { .. } | CreditsPlan::Unknown, _)
            | (_, Some(WhyOut::SignIn | WhyOut::Unknown)) =>
                CreditsAction::None,
            _ if self.plan_active() && topup => CreditsAction::BuyCredits,
            _ if !self.plan_active() && start => CreditsAction::SeePlan,
            _ => CreditsAction::None,
        }
    }

    fn plan_payer_ready(&self) -> bool {
        match self.methods.plan {
            Some(MethodPick {
                method: PayMethod::Card,
                ..
            }) => self.methods.card.is_some(),
            Some(MethodPick {
                method: PayMethod::Wallet,
                wallet: Some(id),
            }) => self.wallet_by_id(id).is_some_and(helpers::wallet_pays),
            _ => false,
        }
    }
}
