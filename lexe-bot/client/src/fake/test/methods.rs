//! The card, the wallets and what each is picked for: each scenario of
//! them, as a UI sees it, and the server's rules that the fake copies.

use lexe_bot_core::api::{
    self, PlanCheckoutRequest, SaveCardRequest, TopUpRequest,
};

use super::*;
use crate::{
    intent::ConnectHow,
    view::{CardView, PayWith, PlanStanding},
};

/// 2027-01-15, in unix seconds.
const NOW: u64 = 1_800_000_000;

/// The scenarios of several methods.
const SCENARIOS: [Scenario; 9] = [
    Scenario::MethodsNoPlan,
    Scenario::Methods,
    Scenario::PlanExtraInUse,
    Scenario::PlanRenewalOff,
    Scenario::PlanDue,
    Scenario::PlanDueCard,
    Scenario::PlanPaused,
    Scenario::PlanRetryFails,
    Scenario::PlanEnded,
];

/// The account of `scenario`, one of [`Scenario::Methods`] and those as
/// it, at [`NOW`], and the ids of its Alby Hub and Coinos.
fn world(scenario: Scenario) -> (World, i64, i64) {
    let mut world = World::seed(NOW * 1000);
    world.methods_scenario(scenario, NOW * 1000);
    let ids = world.methods.wallets.iter().map(|wallet| wallet.id);
    let [alby, coinos] = ids.collect::<Vec<_>>()[..] else {
        panic!("Not two wallets");
    };
    (world, alby, coinos)
}

/// The pick of the wallet whose id is `id`.
fn wallet_pick(id: i64) -> Option<MethodPick> {
    Some(MethodPick {
        method: api::PayMethod::Wallet,
        wallet: Some(id),
    })
}

const CARD_PICK: Option<MethodPick> = Some(MethodPick {
    method: api::PayMethod::Card,
    wallet: None,
});

/// Pays `purchase` in `world` at [`NOW`], which settles as `state`.
fn pay(
    world: &mut World,
    purchase: Purchase,
    state: api::PaymentState,
) -> Payment {
    let (payment, wallet) =
        world.start_payment(&purchase, NOW, NOW).expect("Started");
    world.settle(payment, &purchase, wallet, state, NOW)
}

/// Each scenario shows the Visa, its wallets, each paying or not, what
/// each is picked for, and the plan's standing, as its doc says.
#[tokio::test(start_paused = true)]
async fn shows_each_methods_scenario() {
    let visa = Some(CardView {
        name: "Visa ending in 4242".to_owned(),
    });
    for scenario in SCENARIOS {
        let client = client(scenario);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.clone().unwrap();
        let methods = &credits.methods;
        assert_eq!(methods.card, visa, "{scenario:?}");
        let wallets = methods.wallets.iter();
        let wallets = wallets.map(|w| (w.name.as_str(), w.pays));
        let wallets = wallets.collect::<Vec<_>>();
        let id = |n: usize| PayWith::Wallet {
            id: methods.wallets[n].id,
        };
        let standing = credits.plan.as_ref().map(|plan| &plan.standing);

        if scenario == Scenario::MethodsNoPlan {
            assert_eq!(wallets, [("Alby Hub", true)]);
            assert_eq!(
                (methods.plan, methods.top_up),
                (Some(id(0)), Some(id(0)))
            );
            assert_eq!(standing, None);
            assert_eq!(credits.why_out, Some(WhyOut::NoPlan));
            continue;
        }
        let picks = match scenario {
            Scenario::PlanDueCard => (Some(PayWith::Card), Some(id(1))),
            _ => (Some(id(0)), Some(id(1))),
        };
        assert_eq!((methods.plan, methods.top_up), picks, "{scenario:?}");
        let alby = &methods.wallets[0];
        assert!(alby.expires_at.is_some(), "{scenario:?}");

        match scenario {
            Scenario::Methods
            | Scenario::PlanExtraInUse
            | Scenario::PlanRenewalOff => {
                let coinos_pays = scenario != Scenario::PlanRenewalOff;
                let both = [("Alby Hub", true), ("Coinos", coinos_pays)];
                assert_eq!(wallets, both, "{scenario:?}");
                let Some(PlanStanding::Active { renews, free, .. }) = standing
                else {
                    panic!("{scenario:?} not active");
                };
                let on = scenario != Scenario::PlanRenewalOff;
                assert_eq!((*renews, *free), (on, false), "{scenario:?}");
                assert_eq!(credits.why_out, None, "{scenario:?}");
                let from = match scenario {
                    Scenario::PlanExtraInUse =>
                        "0 of this week's 5,000 weekly credits are left, and \
                         8,765 are extra credits.",
                    _ =>
                        "3,000 of this week's 5,000 weekly credits are left, \
                         and 12,345 are extra credits.",
                };
                let shown = credits.spendable_from.as_deref();
                assert_eq!(shown, Some(from), "{scenario:?}");
            }
            Scenario::PlanDue
            | Scenario::PlanDueCard
            | Scenario::PlanPaused
            | Scenario::PlanRetryFails => {
                let Some(PlanStanding::Due { due }) = standing else {
                    panic!("{scenario:?} not due");
                };
                let paused = scenario == Scenario::PlanPaused;
                assert_eq!(due.paused, paused, "{scenario:?}");
                assert_eq!((due.months, due.price.as_str()), (1, "$25"));
                let failure = due.failure.as_ref().unwrap();
                let (wallet, why) = match scenario {
                    Scenario::PlanDueCard => (None, "Your card was declined."),
                    _ => (
                        Some("Alby Hub"),
                        "The wallet has too little to pay $25",
                    ),
                };
                assert_eq!(failure.wallet.as_deref(), wallet, "{scenario:?}");
                assert_eq!(failure.why.as_deref(), Some(why), "{scenario:?}");
                assert!(failure.next_attempt_at.is_some(), "{scenario:?}");
                // The plan's wallet, whose try failed, is tried again.
                let retrying =
                    matches!(alby.standing, WalletStanding::Retrying { .. });
                let by_wallet = scenario != Scenario::PlanDueCard;
                assert_eq!(retrying, by_wallet, "{scenario:?}");
                assert!(alby.pays);
                let why_out = paused.then_some(WhyOut::Lapsed);
                assert_eq!(credits.why_out, why_out, "{scenario:?}");
            }
            Scenario::PlanEnded => {
                assert_eq!(wallets, [("Alby Hub", false), ("Coinos", true)]);
                let Some(PlanStanding::Ended { comeback, free, .. }) = standing
                else {
                    panic!("Not ended");
                };
                assert!(!free);
                let restart = (comeback.months, comeback.price.as_str());
                assert_eq!(restart, (1, "$25"));
                assert_eq!(credits.why_out, Some(WhyOut::Ended));
                assert_eq!(credits.balance, "12,345 credits");
            }
            _ => unreachable!("Not a case"),
        }
    }
}

/// Retrying what the plan owes is paid a few seconds later by the Alby
/// Hub, at once by the Visa, or refused, as the scenario says. Paid, the
/// plan is active again; refused, the try is recorded, and the plan stays
/// due.
#[tokio::test(start_paused = true)]
async fn retries_the_plan_as_each_scenario_says() {
    let standing = |m: &Mirror| {
        let plan = m.credits.as_ref()?.plan.as_ref();
        plan.map(|plan| plan.standing.clone())
    };
    let cases = [
        (Scenario::PlanDue, true),
        (Scenario::PlanDueCard, true),
        (Scenario::PlanPaused, true),
        (Scenario::PlanRetryFails, false),
    ];
    for (scenario, pays) in cases {
        let client = client(scenario);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let Some(PlanStanding::Due { due }) = standing(&ui.mirror) else {
            panic!("{scenario:?} not due");
        };
        let tried = due.failure.unwrap().at;
        client.dispatch(Intent::RetryPlan);
        ui.until("settled", |m| {
            payment(m).is_some_and(|p| {
                matches!(
                    p.state,
                    PaymentState::Paid { .. } | PaymentState::Failed { .. }
                )
            })
        })
        .await;
        let shown = payment(&ui.mirror).unwrap().clone();
        assert_eq!(shown.months, Some(1), "{scenario:?}");
        if pays {
            let paid = matches!(
                shown.state,
                PaymentState::Paid {
                    paid_until: Some(_)
                }
            );
            assert!(paid, "{scenario:?}");
            ui.until("active", |m| {
                matches!(standing(m), Some(PlanStanding::Active { .. }))
            })
            .await;
            continue;
        }
        let PaymentState::Failed { why, .. } = &shown.state else {
            unreachable!("Settled");
        };
        let why = why.as_deref();
        assert_eq!(why, Some("The wallet has too little to pay"));
        ui.until("the try recorded", |m| match standing(m) {
            Some(PlanStanding::Due { due }) =>
                due.failure.is_some_and(|failure| failure.at > tried),
            _ => false,
        })
        .await;
    }
}

/// A wallet connects as the server stores it: the account's first method
/// is picked for both; a name is numbered clear of the others'; a wallet
/// connects again in its own place, with its id and picks, unless it is
/// gone; and an account connects 10 at most.
#[test]
fn connects_wallets_as_the_server_does() {
    let mut world = World::seed(NOW * 1000);
    world.methods = PayMethods::default();
    let nwc = api::WalletKind::Nwc;
    let alby = world.connect_wallet(nwc, "Alby Hub", None, NOW).unwrap();
    let picks = |world: &World| (world.methods.plan, world.methods.topup);
    assert_eq!(picks(&world), (wallet_pick(alby), wallet_pick(alby)));

    let second = world.connect_wallet(nwc, "Alby Hub", None, NOW).unwrap();
    assert_ne!(second, alby);
    assert_eq!(picks(&world), (wallet_pick(alby), wallet_pick(alby)));
    world.methods.topup = wallet_pick(second);
    let again = world.connect_wallet(nwc, "Alby Hub", Some(second), NOW + 60);
    assert_eq!(again, Ok(second));
    let names = |world: &World| {
        let wallets = world.methods.wallets.iter();
        wallets.map(|w| (w.id, w.name.clone())).collect::<Vec<_>>()
    };
    let numbered = vec![
        (alby, "Alby Hub".to_owned()),
        (second, "Alby Hub 2".to_owned()),
    ];
    assert_eq!(names(&world), numbered);
    assert_eq!(world.wallet(second).unwrap().connected_at, NOW + 60);
    assert_eq!(picks(&world), (wallet_pick(alby), wallet_pick(second)));

    // One that replaces a wallet gone is new.
    let lexe = api::WalletKind::Lexe;
    let new = world.connect_wallet(lexe, "Lexe", Some(99), NOW).unwrap();
    assert!(new > second);

    for n in world.methods.wallets.len()..10 {
        let name = format!("Wallet {n}");
        world.connect_wallet(nwc, &name, None, NOW).unwrap();
    }
    let refused = world.connect_wallet(nwc, "Coinos", None, NOW).unwrap_err();
    let words = "An account connects 10 wallets at most. Disconnect one first.";
    assert_eq!(refused.message, words);
    let replaced = world.connect_wallet(nwc, "Coinos", Some(alby), NOW);
    assert_eq!(replaced, Ok(alby));
}

/// The wallet a request naming none means is the plan's pick if it is a
/// wallet, else the top-ups', else the oldest.
#[test]
fn means_a_wallet_as_the_server_does() {
    let (mut world, alby, coinos) = world(Scenario::Methods);
    let meant = |world: &World| world.default_wallet().map(|w| w.id);
    assert_eq!(meant(&world), Some(alby));
    world.methods.plan = CARD_PICK;
    assert_eq!(meant(&world), Some(coinos));
    world.methods.topup = None;
    assert_eq!(meant(&world), Some(alby));
}

/// Removing a wallet takes the picks that name it, and the switch with the
/// plan's; what pays for the plan changes only while its months last, to
/// a method that can pay, the switch going on where nothing was picked;
/// and the switch off while the plan is due ends it at once, owing what
/// coming back costs.
#[test]
fn changes_the_methods_as_the_server_does() {
    let (mut world, alby, coinos) = world(Scenario::Methods);
    let renews = |world: &World| world.plan.as_ref().unwrap().renews;
    world.remove_wallet(coinos, NOW);
    assert_eq!(world.methods.topup, None);
    assert!(renews(&world));
    world.remove_wallet(alby, NOW);
    assert_eq!(world.methods.plan, None);
    assert!(!renews(&world));

    let refused = |pick: Option<MethodPick>, world: &mut World| {
        world
            .set_plan_method(pick.unwrap(), NOW)
            .unwrap_err()
            .message
    };
    assert_eq!(refused(wallet_pick(alby), &mut world), "No such wallet");
    world.set_plan_method(CARD_PICK.unwrap(), NOW).unwrap();
    assert_eq!(world.methods.plan, CARD_PICK);
    assert!(renews(&world));

    // Due.
    world.plan.as_mut().unwrap().paid_until = NOW - 60;
    let words = "The plan's method changes only while its months last; a \
                 checkout pays what is due";
    assert_eq!(refused(CARD_PICK, &mut world), words);
    assert!(world.plan_status(NOW).unwrap().due.is_some());
    world.set_renewal(false, NOW).unwrap();
    let plan = world.plan_status(NOW).unwrap();
    assert_eq!(plan.state, api::PlanState::Lapsed);
    assert_eq!(plan.due, None);
    let comeback = plan.comeback.unwrap();
    assert_eq!((comeback.periods, comeback.cents), (1, 2_500));
}

/// What is picked for a free plan renews it, the method picked already too;
/// a paid one's switch stays off.
#[test]
fn renews_a_free_plan_by_what_is_picked() {
    let renews = |world: &World| world.plan.as_ref().unwrap().renews;
    for (method, on) in [
        (api::PayMethod::Comp, true),
        (api::PayMethod::Wallet, false),
    ] {
        let (mut world, alby, coinos) = world(Scenario::Methods);
        world.plan.as_mut().unwrap().method = method;
        assert_eq!(world.methods.plan, wallet_pick(alby));

        for pick in [wallet_pick(alby), wallet_pick(coinos), CARD_PICK] {
            world.set_renewal(false, NOW).unwrap();
            world.set_plan_method(pick.unwrap(), NOW).unwrap();
            assert_eq!(renews(&world), on, "{method:?}, {pick:?}");
        }

        world.set_renewal(false, NOW).unwrap();
        world.methods.card = None;
        let save = Purchase::Card(SaveCardRequest { for_plan: true });
        pay(&mut world, save, api::PaymentState::Paid);
        assert_eq!(renews(&world), on, "{method:?}, a card saved");
    }
}

/// A failed try of what is due, by the plan's pick, is the plan's failure,
/// tried again 8 hours on; one by another method isn't. Paid, a checkout
/// pays the months due, its method is then the plan's, with the failure
/// gone; a top-up's method the top-ups'; and a card saved for the plan the
/// plan's.
#[test]
fn picks_what_paid_as_the_server_does() {
    let (mut world, alby, coinos) = world(Scenario::PlanDue);
    world.failure = None;
    let failure = |world: &World| {
        let plan = world.plan_status(NOW).unwrap();
        plan.due.unwrap().failure
    };
    let retry = Purchase::Retry(wallet_pick(alby).unwrap());
    pay(&mut world, retry, api::PaymentState::Failed);
    let failed = failure(&world).unwrap();
    assert_eq!(
        (failed.at, failed.wallet.as_deref()),
        (NOW, Some("Alby Hub"))
    );
    assert_eq!(failed.next_attempt_at, Some(NOW + 8 * 60 * 60));
    let by_coinos = Purchase::Plan(PlanCheckoutRequest {
        method: api::PayMethod::Wallet,
        wallet: Some(coinos),
    });
    world.failure = None;
    pay(&mut world, by_coinos.clone(), api::PaymentState::Failed);
    assert_eq!(failure(&world), None);

    let paid_until = world.plan.as_ref().unwrap().paid_until;
    let paid = pay(&mut world, by_coinos, api::PaymentState::Paid);
    assert_eq!(paid.periods, 1);
    let plan = world.plan_status(NOW).unwrap();
    assert_eq!(plan.paid_until, paid_until + World::MONTH_SECS);
    assert_eq!((plan.state, plan.due), (api::PlanState::Active, None));
    assert_eq!(world.methods.plan, wallet_pick(coinos));

    let top_up = Purchase::TopUp(TopUpRequest {
        cents: 2_500,
        method: api::PayMethod::Card,
        idempotency_key: None,
        wallet: None,
    });
    pay(&mut world, top_up, api::PaymentState::Paid);
    assert_eq!(world.methods.topup, CARD_PICK);

    world.methods.card = None;
    let save = Purchase::Card(SaveCardRequest { for_plan: true });
    let saved = pay(&mut world, save, api::PaymentState::Paid);
    assert_eq!((saved.periods, saved.cents), (0, 0));
    assert!(world.methods.card.is_some());
    assert_eq!(world.methods.plan, CARD_PICK);
}

/// In `methods`, the plan's method changes, a wallet is removed, and
/// another connects in the place of one, the flow showing which.
#[tokio::test(start_paused = true)]
async fn changes_the_methods_as_asked() {
    let client = client(Scenario::Methods);
    let mut ui = Ui::new(&client);
    ui.until("the credit", |m| m.credits.is_some()).await;
    let methods = |m: &Mirror| m.credits.as_ref().unwrap().methods.clone();
    let wallets = methods(&ui.mirror).wallets;
    let [alby, coinos] = wallets.iter().map(|w| w.id).collect::<Vec<_>>()[..]
    else {
        panic!("Not two wallets");
    };

    let coinos_pays = PayWith::Wallet { id: coinos };
    let by_coinos = Some(coinos_pays);
    client.dispatch(Intent::SetPlanMethod { by: coinos_pays });
    ui.until("changed", |m| methods(m).plan == by_coinos).await;
    client.dispatch(Intent::RemoveWallet { id: alby });
    ui.until("removed", |m| methods(m).wallets.len() == 1).await;

    client.dispatch(Intent::ConnectWallet {
        how: ConnectHow::Lexe,
        replaces: Some(coinos),
    });
    let connect = |m: &Mirror| m.credits.as_ref()?.connect.clone();
    ui.until("connected", |m| {
        connect(m).is_some_and(|c| c.state == ConnectState::Connected)
    })
    .await;
    let shown = connect(&ui.mirror).unwrap();
    assert_eq!((shown.replaces, shown.wallet), (Some(coinos), Some(coinos)));
    ui.until("in its place", |m| {
        let wallets = methods(m).wallets;
        let names = wallets.iter().map(|w| (w.id, w.name.as_str()));
        names.eq([(coinos, "Lexe")])
    })
    .await;
    assert_eq!(methods(&ui.mirror).plan, by_coinos);
    assert!(ui.errors.is_empty(), "{:?}", ui.errors);
}
