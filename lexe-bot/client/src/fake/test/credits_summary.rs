use super::*;
use crate::view::{
    CreditsAction, CreditsPlan, CreditsPlanPrice, CreditsRefill,
    CreditsStanding, CreditsSummary,
};

const DAY: u64 = 24 * 60 * 60;
const NOW: u64 = 1_798_720_200;

async fn read(scenario: Scenario, pays: Pays) -> CreditsView {
    let platform = Arc::new(NativePlatform::new(Handle::current()));
    let client = Client::fake(platform, scenario, pays, true);
    let mut ui = Ui::new(&client);
    ui.until("the credits summary", |mirror| {
        mirror
            .credits
            .as_ref()
            .is_some_and(|view| view.summary.is_some())
    })
    .await;
    ui.mirror.credits.unwrap()
}

fn expected() -> CreditsSummary {
    CreditsSummary {
        left: 0,
        refill: None,
        standing: CreditsStanding::Normal,
        action: CreditsAction::None,
        plan: CreditsPlan::NoPlan,
        plan_price: Some(usd_price("$25")),
        plan_weekly_credits: 5_000,
        weekly_left: 0,
        saved: 0,
        owed: 0,
        daily_credits: None,
        trial_waiting: None,
        computer_spent: false,
    }
}

#[tokio::test(start_paused = true)]
async fn free_credits_summaries() {
    use CreditsAction::{AddEmail, SeePlan};
    use CreditsStanding::*;
    use Scenario::*;

    let cases = [
        (FreeDayLeft, 62, 0, Normal, SeePlan, false),
        (FreeDayLow, 8, 0, Low, SeePlan, false),
        (
            FreeDaySpent,
            0,
            0,
            Out {
                why: WhyOut::DaySpent,
            },
            SeePlan,
            false,
        ),
        (FreeDoor, 0, 0, Out { why: WhyOut::Door }, AddEmail, false),
        (FreeTrial, 2_462, 2_400, Normal, SeePlan, false),
        (FreeComputerSpent, 62, 0, Normal, SeePlan, true),
    ];
    for (scenario, left, saved, standing, action, computer_spent) in cases {
        let platform = NativePlatform::new(Handle::current());
        let next_day = || (platform.now_ms() / 1000 / DAY + 1) * DAY;
        let before = next_day();
        let view = read(scenario, Pays::Here).await;
        let after = next_day();
        let summary = view.summary.unwrap();
        let refill = summary.refill;
        if scenario == FreeDoor {
            assert_eq!(refill, None);
        } else {
            assert!(
                matches!(
                    refill,
                    Some(CreditsRefill::Daily { credits: 100, at })
                        if at == before || at == after
                ),
                "{scenario:?}: {refill:?}"
            );
        }
        assert_eq!(
            summary,
            CreditsSummary {
                left,
                refill,
                standing,
                action,
                plan: CreditsPlan::Free,
                saved,
                daily_credits: Some(100),
                computer_spent,
                ..expected()
            },
            "{scenario:?}",
        );
    }
}

#[tokio::test(start_paused = true)]
async fn active_credits_summaries() {
    use CreditsPlan::*;
    use CreditsStanding::*;
    use Scenario::*;

    for (scenario, left, weekly_left, saved, owed, standing) in [
        (SignedIn, 15_345, 3_000, 12_345, 0, Normal),
        (
            PlanWeekSpent,
            0,
            0,
            0,
            0,
            Out {
                why: WhyOut::UsedUp,
            },
        ),
        (
            PlanUsedUp,
            0,
            0,
            0,
            1_234,
            Out {
                why: WhyOut::UsedUp,
            },
        ),
        (
            NoCredit,
            0,
            0,
            0,
            420,
            Out {
                why: WhyOut::BelowZero,
            },
        ),
        (PlanNoExtra, 3_000, 3_000, 0, 0, Normal),
        (PlanExtraInUse, 8_765, 0, 8_765, 0, Normal),
        (PlanRenewalOff, 15_345, 3_000, 12_345, 0, Normal),
        (PlanComped, 15_345, 3_000, 12_345, 0, Normal),
        (PlanApple, 15_345, 3_000, 12_345, 0, Normal),
        (PlanAppleEnds, 15_345, 3_000, 12_345, 0, Normal),
        (PlanAppleThenCard, 15_345, 3_000, 12_345, 0, Normal),
    ] {
        let view = read(scenario, Pays::Here).await;
        let week = view.plan.unwrap().allowance.unwrap().resets_at;
        let until = week + 13 * DAY;
        let files_at = Some(until + 45 * DAY);
        let plan = match scenario {
            PlanRenewalOff | PlanAppleEnds => Ends {
                at: until,
                files_at,
            },
            PlanComped => Complimentary { until, files_at },
            _ => Renews { at: until },
        };
        assert_eq!(
            view.summary.unwrap(),
            CreditsSummary {
                left,
                refill: Some(CreditsRefill::Weekly { at: week }),
                standing,
                action: CreditsAction::BuyCredits,
                plan,
                plan_price: match scenario {
                    PlanApple | PlanAppleEnds | PlanAppleThenCard => None,
                    _ => Some(usd_price("$25")),
                },
                weekly_left,
                saved,
                owed,
                ..expected()
            },
            "{scenario:?}",
        );
    }
}

#[tokio::test(start_paused = true)]
async fn payment_problems_have_no_refill() {
    for (scenario, paused) in
        [(Scenario::PlanDueCard, false), (Scenario::PlanPaused, true)]
    {
        let view = read(scenario, Pays::Here).await;
        let PlanStanding::Due { due } = view.plan.unwrap().standing else {
            panic!("Expected a due plan in {scenario:?}");
        };
        let (left, weekly_left, standing) = if paused {
            (
                0,
                0,
                CreditsStanding::Out {
                    why: WhyOut::Lapsed,
                },
            )
        } else {
            (15_345, 3_000, CreditsStanding::Normal)
        };
        assert_eq!(
            view.summary.unwrap(),
            CreditsSummary {
                left,
                standing,
                action: CreditsAction::ReviewPayment,
                plan: CreditsPlan::PaymentDue {
                    since: due.since,
                    grace_until: due.since + DAY,
                    paused,
                    files_at: Some(due.since + 45 * DAY),
                    failed_price: Some("$25".to_owned()),
                },
                weekly_left,
                saved: 12_345,
                ..expected()
            },
            "{scenario:?}",
        );
    }
    let view = read(Scenario::PlanAppleRetrying, Pays::ThroughApple).await;
    let PlanStanding::Retrying { since, breaks_at } =
        view.plan.unwrap().standing
    else {
        panic!("Expected Apple billing retry");
    };
    assert_eq!(
        view.summary.unwrap(),
        CreditsSummary {
            standing: CreditsStanding::Out {
                why: WhyOut::Retrying
            },
            action: CreditsAction::ReviewPayment,
            plan: CreditsPlan::AppleRetrying {
                since,
                files_at: Some(breaks_at)
            },
            plan_price: Some(store_price()),
            saved: 12_345,
            ..expected()
        },
    );
}

#[tokio::test(start_paused = true)]
async fn storefront_actions() {
    use CreditsAction::*;
    use Scenario::*;

    for (scenario, elsewhere, apple) in [
        (FreeDaySpent, None, SeePlan),
        (FreeDoor, AddEmail, AddEmail),
        (PlanApple, None, BuyCredits),
        (PlanDueCard, None, None),
        (PlanAppleRetrying, ReviewPayment, ReviewPayment),
    ] {
        let view = read(scenario, Pays::Elsewhere).await.summary.unwrap();
        assert_eq!(view.action, elsewhere, "{scenario:?}");
        let view = read(scenario, Pays::ThroughApple).await.summary.unwrap();
        assert_eq!(view.action, apple, "{scenario:?}");
    }

    let mut world = World::new(Some(EMAIL.to_owned()), NOW * 1000);
    world.pays = Pays::ThroughApple;
    world.offer.apple.as_mut().unwrap().packs.clear();
    assert_eq!(world_summary(&world).action, CreditsAction::None);
    world.offer.apple = Option::None;
    assert_eq!(world_summary(&world).action, CreditsAction::None);
}

#[tokio::test(start_paused = true)]
async fn price_follows_the_plan_payment_method() {
    use Scenario::*;

    let usd = || usd_price("$25");
    for (scenario, here, apple) in [
        (FreeDayLeft, Some(usd()), store_price()),
        (PlanNone, Some(usd()), store_price()),
        (SignedIn, Some(usd()), usd()),
        (PlanCancelled, Some(usd()), usd()),
        (PlanDueCard, Some(usd()), usd()),
        (PlanApple, None, store_price()),
        (PlanAppleEnds, None, store_price()),
        (PlanAppleThenCard, None, store_price()),
        (PlanAppleRetrying, None, store_price()),
    ] {
        for (pays, price) in [
            (Pays::Here, here.clone()),
            (Pays::Elsewhere, here),
            (Pays::ThroughApple, Some(apple)),
        ] {
            let summary = read(scenario, pays).await.summary.unwrap();
            assert_eq!(summary.plan_price, price, "{scenario:?}, {pays:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_ended_plan_restarts_at_the_storefront_price() {
    // The card and the restart offered on Apple use the same StoreKit
    // product, whose localized amount is supplied by the app.
    let apple = read(Scenario::PlanLapsed, Pays::ThroughApple).await;
    assert!(matches!(
        apple.plan.unwrap().standing,
        PlanStanding::Ended { .. }
    ));
    let product = apple.offer.apple.unwrap().plan_product;
    let summary = apple.summary.unwrap();
    assert_eq!(summary.action, CreditsAction::SeePlan);
    assert_eq!(
        summary.plan_price,
        Some(CreditsPlanPrice::AppStore { product })
    );

    // Where Apple does not sell, the ended Apple plan has a USD restart.
    for pays in [Pays::Here, Pays::Elsewhere] {
        let view = read(Scenario::PlanAppleEnded, pays).await;
        let PlanStanding::Ended { comeback, .. } = view.plan.unwrap().standing
        else {
            panic!("Expected an ended Apple plan");
        };
        let summary = view.summary.unwrap();
        assert_eq!(comeback.price, view.offer.plan_price);
        assert_eq!(summary.plan_price, Some(usd_price(&comeback.price)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_broken_plan_starts_again_at_the_storefront_price() {
    let apple = read(Scenario::ComputerDeleted, Pays::ThroughApple).await;
    assert!(matches!(
        apple.plan.unwrap().standing,
        PlanStanding::Broken { .. }
    ));
    let product = apple.offer.apple.unwrap().plan_product;
    let summary = apple.summary.unwrap();
    assert_eq!(summary.action, CreditsAction::SeePlan);
    assert_eq!(
        summary.plan_price,
        Some(CreditsPlanPrice::AppStore { product })
    );

    for pays in [Pays::Here, Pays::Elsewhere] {
        let view = read(Scenario::ComputerDeletedApple, pays).await;
        assert!(matches!(
            view.plan.unwrap().standing,
            PlanStanding::Broken { .. }
        ));
        let summary = view.summary.unwrap();
        assert_eq!(summary.plan_price, Some(usd_price(&view.offer.plan_price)));
    }
}

#[test]
fn price_uses_due_cents_and_needs_an_apple_product() {
    let mut world = World::seed(NOW * 1000);
    world.methods_scenario(Scenario::PlanDueCard, NOW * 1000);
    world.offer.plan_cents = 1_800;
    for pays in [Pays::Here, Pays::ThroughApple] {
        world.pays = pays;
        assert_eq!(world_summary(&world).plan_price, Some(usd_price("$25")));
    }
    world.plan.as_mut().unwrap().paid_until = NOW - 3 * DAY;
    world.plan.as_mut().unwrap().state = PlanState::Lapsed;
    let paused = world_summary(&world);
    assert!(matches!(
        paused.plan,
        CreditsPlan::PaymentDue { paused: true, .. }
    ));
    assert_eq!(paused.plan_price, Some(usd_price("$25")));

    world.plan.as_mut().unwrap().state = PlanState::Unknown;
    let unknown = world_summary(&world);
    assert_eq!(unknown.plan, CreditsPlan::Unknown);
    assert_eq!(unknown.plan_price, paused.plan_price);

    let mut world = World::seed(NOW * 1000);
    world.apple_scenario(Scenario::PlanApple, NOW * 1000);
    world.pays = Pays::ThroughApple;
    world.offer.apple.as_mut().unwrap().plan_product.clear();
    assert_eq!(world_summary(&world).plan_price, None);
    world.offer.apple = None;
    assert_eq!(world_summary(&world).plan_price, None);
}

#[test]
fn free_eligibility_and_the_two_pools() {
    let mut world = World::new(Some(EMAIL.to_owned()), NOW * 1000);
    world.free_scenario(Scenario::FreeTrial, NOW);
    world.free.as_mut().unwrap().used_micro = 100_000;
    let saved = world_summary(&world);
    assert_eq!(saved.left, 2_400);
    assert_eq!(saved.standing, CreditsStanding::Normal);
    assert!(matches!(saved.refill, Some(CreditsRefill::Daily { .. })));

    world.balance_micro = 0;
    let free = world.free.as_mut().unwrap();
    free.paused = Some(FreePause::SignIn);
    free.trial.state = Some(TrialState::Waiting);
    let paused = world_summary(&world);
    assert_eq!(
        paused.standing,
        CreditsStanding::Out {
            why: WhyOut::SignIn
        },
    );
    assert_eq!(paused.action, CreditsAction::None);
    assert_eq!(paused.refill, None);
    assert_eq!(paused.trial_waiting, Some(2_500));
}

#[test]
fn low_balances_and_a_charge_that_skips_low() {
    use CreditsStanding::{Low, Normal, Out};

    let mut world = World::new(Some(EMAIL.to_owned()), NOW * 1000);
    world.free_scenario(Scenario::FreeDayLeft, NOW);
    for (used, standing) in [
        (89_999, Normal),
        (90_000, Low),
        (99_999, Low),
        (
            100_000,
            Out {
                why: WhyOut::DaySpent,
            },
        ),
    ] {
        world.free.as_mut().unwrap().used_micro = used;
        assert_eq!(world_summary(&world).standing, standing, "{used}");
    }
    world.free_scenario(Scenario::FreeDayLeft, NOW);
    assert_eq!(world_summary(&world).standing, Normal);
    world.charge(62_000, false);
    let charged = world_summary(&world);
    assert_eq!(
        charged.standing,
        Out {
            why: WhyOut::DaySpent
        }
    );
    assert_eq!(charged.left, 0);

    let mut world = World::new(Some(EMAIL.to_owned()), NOW * 1000);
    // The entire weekly allowance is spent, but saved credits can pay.
    let plan = world.plan.as_mut().unwrap();
    plan.allowance.as_mut().unwrap().used_micro = 5_000_000;
    for (saved, standing) in [
        (500_001, Normal),
        (500_000, Low),
        (1, Low),
        (
            0,
            Out {
                why: WhyOut::UsedUp,
            },
        ),
    ] {
        world.balance_micro = saved;
        assert_eq!(world_summary(&world).standing, standing, "{saved}");
    }
}

#[test]
fn an_ending_plan_only_refills_while_it_can_run() {
    let mut world = World::new(Some(EMAIL.to_owned()), NOW * 1000);
    let at = world.plan.as_ref().unwrap().allowance.unwrap().resets_at;
    for (until, expected) in [
        (at + 1, Some(CreditsRefill::Weekly { at })),
        (at, None),
        (at - 1, None),
    ] {
        world.plan.as_mut().unwrap().paid_until = until;
        assert_eq!(world_summary(&world).refill, expected, "{until}");
    }
}

#[test]
fn a_due_plan_omits_even_a_refill_during_grace() {
    let mut world = World::seed(NOW * 1000);
    world.methods_scenario(Scenario::PlanDueCard, NOW * 1000);
    let plan = world.plan.as_mut().unwrap();
    plan.allowance.as_mut().unwrap().resets_at = NOW + 60;
    let summary = world_summary(&world);
    assert!(matches!(
        summary.plan,
        CreditsPlan::PaymentDue { grace_until, paused: false, .. }
            if grace_until > NOW + 60
    ));
    assert_eq!(summary.refill, None);
}

fn store_price() -> CreditsPlanPrice {
    CreditsPlanPrice::AppStore {
        product: "bot.lexe.plan.monthly".to_owned(),
    }
}

fn usd_price(amount: &str) -> CreditsPlanPrice {
    CreditsPlanPrice::Usd {
        amount: amount.to_owned(),
    }
}

fn world_summary(world: &World) -> CreditsSummary {
    world
        .account(NOW, Copies::default())
        .state
        .credits_view()
        .unwrap()
        .summary
        .unwrap()
}
