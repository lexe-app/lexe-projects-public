//! The ways an account pays: the card, the wallets and what each is picked
//! for, as the views show them, and the requests that pay by them, change
//! them, and connect and remove a wallet.

use lexe_bot_core::api::{CardStatus, PlanDue};

use super::*;
use crate::{
    intent::ConnectHow,
    view::{
        CardView, CreditsChange, MethodsView, PayWith,
        PaymentPurpose as ShownPurpose, PlanStanding,
    },
};

/// A Visa, and two wallets: Alby Hub, picked for the plan, and Coinos,
/// picked for extra credits.
fn methods() -> PayMethods {
    let coinos = WalletStatus {
        id: 2,
        ..connected_wallet(WireWalletKind::Nwc, "Coinos")
    };
    let pick = |wallet| MethodPick {
        method: WirePayMethod::Wallet,
        wallet: Some(wallet),
    };
    PayMethods {
        card: Some(CardStatus {
            brand: Some("visa".to_owned()),
            last4: Some("4242".to_owned()),
        }),
        wallets: vec![
            connected_wallet(WireWalletKind::Nwc, "Alby Hub"),
            coinos,
        ],
        plan: Some(pick(1)),
        topup: Some(pick(2)),
    }
}

/// A device signed up, with `plan` and [`methods`], and its credit read.
async fn signed_up_with_methods(
    plan: Option<PlanStatus>,
) -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    {
        let mut servers = platform.servers();
        servers.plan = plan;
        servers.methods = methods();
        servers.wallet = Some(servers.methods.wallets[0].clone());
    }
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    watch
        .until("the methods", |w| {
            shown(w).is_some_and(|methods| !methods.wallets.is_empty())
        })
        .await;
    (client, platform, watch)
}

fn shown(w: &Watch) -> Option<&MethodsView> {
    w.credits.as_ref().map(|credits| &credits.methods)
}

fn changing(w: &Watch) -> Option<CreditsChange> {
    w.credits.as_ref()?.changing
}

/// The requests sent to `path`, each as `T`, in order.
fn sent<T: DeserializeOwned>(platform: &TestPlatform, path: &str) -> Vec<T> {
    let servers = platform.servers();
    let sent = servers.paid.iter().filter(|(to, _)| to == path);
    sent.map(|(_, body)| serde_json::from_value(body.clone()).unwrap())
        .collect()
}

/// The paths of the requests that pay or change what pays, in order.
fn paths(platform: &TestPlatform) -> Vec<String> {
    let servers = platform.servers();
    servers.paid.iter().map(|(path, _)| path.clone()).collect()
}

/// A payment in the words `words`, as the client refused it, or the server.
fn failed(words: &'static str) -> impl Fn(&Watch) -> bool {
    move |w| {
        matches!(
            payment(w),
            Some(PaymentState::Failed { error, .. }) if error.message == words
        )
    }
}

/// The card, the wallets, each paying, and what each is picked for show
/// as the server says them. The plan and extra credits are paid by what
/// each intent names: a wallet by its id, which the payment then names.
#[tokio::test]
async fn pays_by_the_method_named() {
    let (client, platform, mut watch) = signed_up_with_methods(None).await;
    let methods = shown(&watch).unwrap().clone();
    let card = CardView {
        name: "Visa ending in 4242".to_owned(),
    };
    assert_eq!(methods.card, Some(card));
    let wallets = methods.wallets.iter();
    let wallets = wallets.map(|w| (w.id, w.name.as_str(), w.pays));
    let both = [(1, "Alby Hub", true), (2, "Coinos", true)];
    assert_eq!(wallets.collect::<Vec<_>>(), both);
    assert_eq!(methods.plan, Some(PayWith::Wallet { id: 1 }));
    assert_eq!(methods.top_up, Some(PayWith::Wallet { id: 2 }));

    let coinos = PayWith::Wallet { id: 2 };
    client.dispatch(Intent::PayPlan { by: coinos });
    watch.until("the plan paid", paid).await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.purpose, ShownPurpose::Plan);
    assert_eq!(shown.wallet.as_deref(), Some("Coinos"));
    let active = |w: &Watch| {
        let plan = w.credits.as_ref().and_then(|c| c.plan.as_ref());
        matches!(plan.map(|p| &p.standing), Some(PlanStanding::Active { .. }))
    };
    watch.until("the plan active", active).await;

    let alby = PayWith::Wallet { id: 1 };
    client.dispatch(Intent::BuyCredits {
        cents: 2_500,
        by: alby,
    });
    let bought = |w: &Watch| {
        let shown = w.credits.as_ref().and_then(|c| c.payment.as_ref());
        paid(w) && shown.is_some_and(|p| p.purpose == ShownPurpose::TopUp)
    };
    watch.until("the credits paid", bought).await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.wallet.as_deref(), Some("Alby Hub"));

    let checkout = PlanCheckoutRequest {
        method: WirePayMethod::Wallet,
        wallet: Some(2),
    };
    assert_eq!(
        sent::<PlanCheckoutRequest>(&platform, "/v1/plan/checkout"),
        [checkout]
    );
    let [top_up] = &sent::<TopUpRequest>(&platform, "/v1/topups")[..] else {
        panic!("Not one top-up");
    };
    assert_eq!(
        (top_up.cents, top_up.method),
        (2_500, WirePayMethod::Wallet)
    );
    assert_eq!(top_up.wallet, Some(1));
    assert!(top_up.idempotency_key.is_some());
    assert_eq!(platform.servers().charges, 2);
}

/// An intent that the server would refuse sends nothing: a payment shows
/// the refusal, and a change of what pays shows it as an error.
#[tokio::test]
async fn refuses_what_the_server_would() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_methods(plan).await;
    let gone = PayWith::Wallet { id: 9 };
    let refused = [
        (
            Intent::PayPlan { by: PayWith::Card },
            "The plan is paid for already.",
        ),
        (Intent::RetryPlan, "Nothing is due on the plan."),
        (
            Intent::AddCard,
            "A card is saved already. Change it on Stripe's page.",
        ),
        (
            Intent::BuyCredits {
                cents: 2_500,
                by: gone,
            },
            "That wallet is no longer connected.",
        ),
    ];
    for (intent, words) in refused {
        client.dispatch(intent);
        watch.until(words, failed(words)).await;
    }

    client.dispatch(Intent::SetPlanMethod { by: gone });
    watch.until("the refusal", |w| !w.errors.is_empty()).await;
    let words = "That wallet is no longer connected.";
    assert_eq!(watch.errors[0].message, words);
    assert_eq!(changing(&watch), None);
    assert_eq!(paths(&platform), Vec::<String>::new());
}

/// A change of what pays for the plan shows as under way until the server
/// answers it and the account is read again, and another change meanwhile
/// is ignored. Picking a card when none is saved saves one, by a page that
/// pays nothing, as adding one does.
#[tokio::test]
async fn changes_what_pays_for_the_plan() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_methods(plan).await;
    let coinos = PayWith::Wallet { id: 2 };
    platform.servers().hold_homes = true;
    client.dispatch(Intent::SetPlanMethod { by: coinos });
    let plan_method = Some(CreditsChange::PlanMethod);
    watch
        .until("changing", |w| changing(w) == plan_method)
        .await;
    servers_hold(&platform, "the change", |s| {
        s.methods.plan.is_some_and(|pick| pick.wallet == Some(2))
    })
    .await;
    client.dispatch(Intent::SetRenewal { renews: false });
    tokio::time::sleep(Duration::from_millis(200)).await;
    platform.servers().hold_homes = false;
    watch
        .until("changed", |w| {
            let pick = shown(w).and_then(|methods| methods.plan);
            changing(w).is_none() && pick == Some(coinos)
        })
        .await;
    assert_eq!(paths(&platform), ["/v1/plan/method"]);
    let change = PlanMethodRequest {
        method: WirePayMethod::Wallet,
        wallet: Some(2),
    };
    assert_eq!(
        sent::<PlanMethodRequest>(&platform, "/v1/plan/method"),
        [change]
    );
    assert!(platform.servers().plan.as_ref().unwrap().renews);

    // No card saved.
    platform.servers().methods.card = None;
    client.dispatch(Intent::RefreshCredits);
    let no_card = |w: &Watch| shown(w).is_some_and(|m| m.card.is_none());
    watch.until("no card", no_card).await;
    for (intent, for_plan) in [
        (Intent::SetPlanMethod { by: PayWith::Card }, true),
        (Intent::AddCard, false),
    ] {
        client.dispatch(Intent::DismissPayment);
        watch.until("none shown", |w| payment(w).is_none()).await;
        client.dispatch(intent);
        let page = |w: &Watch| {
            let shown = w.credits.as_ref().and_then(|c| c.payment.as_ref());
            let card = shown.is_some_and(|p| p.purpose == ShownPurpose::Card);
            card && ready_to_pay(w)
        };
        watch.until("the card's page", page).await;
        let saves = sent::<SaveCardRequest>(&platform, "/v1/card");
        assert_eq!(saves.last(), Some(&SaveCardRequest { for_plan }));
    }
    assert_eq!(sent::<SaveCardRequest>(&platform, "/v1/card").len(), 2);
}

/// A retry of what the plan owes whose answer is lost, though it was paid,
/// is not asked again: the account, read first, shows the plan paid for,
/// and the payment shows it paid, charged once.
#[tokio::test]
async fn reads_a_lost_retry_before_asking_it_again() {
    let plan = PlanStatus {
        due: Some(PlanDue {
            periods: 1,
            cents: 2_500,
            paid_until: 1_802_592_000,
            grace_until: 1_800_086_400,
            failure: None,
        }),
        ..active_plan(false)
    };
    let (client, platform, mut watch) =
        signed_up_with_methods(Some(plan)).await;
    platform.servers().lose_payment_answers = 1;
    client.dispatch(Intent::RetryPlan);
    watch.until("paid", paid).await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.purpose, ShownPurpose::Plan);
    assert_eq!(shown.wallet.as_deref(), Some("Alby Hub"));
    let servers = platform.servers();
    let paid_until = servers.plan.as_ref().map(|plan| plan.paid_until);
    assert_eq!(shown.state, PaymentState::Paid { paid_until });
    assert_eq!(servers.charges, 1);
    drop(servers);
    assert_eq!(paths(&platform), ["/v1/plan/retry"]);
}

/// A wallet removed goes, with what it was picked for; removing one gone
/// already is no error.
#[tokio::test]
async fn removes_a_wallet() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_methods(plan).await;
    let ids = |w: &Watch| {
        let wallets = shown(w).map(|methods| methods.wallets.iter());
        wallets.map(|wallets| wallets.map(|w| w.id).collect::<Vec<_>>())
    };
    let removing = Some(CreditsChange::RemoveWallet { id: 2 });
    client.dispatch(Intent::RemoveWallet { id: 2 });
    watch.until("removing", |w| changing(w) == removing).await;
    watch
        .until("removed", |w| {
            ids(w) == Some(vec![1]) && changing(w).is_none()
        })
        .await;
    assert_eq!(shown(&watch).unwrap().top_up, None);

    client.dispatch(Intent::RemoveWallet { id: 2 });
    watch
        .until("removing again", |w| changing(w) == removing)
        .await;
    watch.until("ended", |w| changing(w).is_none()).await;
    assert_eq!(watch.errors, []);
    assert_eq!(paths(&platform), ["/v1/wallets/2", "/v1/wallets/2"]);
}

/// Each way to connect a wallet goes to the routes of several wallets,
/// saying which it replaces, and the flow shows the wallet it connected:
/// a new one, or the one replaced, in its place.
#[tokio::test]
async fn connects_a_wallet_each_way() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_methods(plan).await;
    let connected = |w: &Watch| {
        let connect = connect(w).filter(|c| c.state == ConnectState::Connected);
        connect.and_then(|connect| connect.wallet)
    };

    // By LexeConnect, a new wallet.
    client.dispatch(Intent::ConnectWallet {
        how: ConnectHow::Lexe,
        replaces: None,
    });
    watch.until("the link", connect_open).await;
    assert_eq!(connect(&watch).unwrap().replaces, None);
    platform.servers().grant("flow-1");
    watch.until("a new one", |w| connected(w) == Some(3)).await;

    // By NWC, in Alby Hub's place.
    client.dispatch(Intent::DismissConnect);
    client.dispatch(Intent::ConnectWallet {
        how: ConnectHow::Nwc {
            wallet: NwcWallet::Alby,
        },
        replaces: Some(1),
    });
    watch
        .until("the page", |w| {
            connect_open(w) && connect(w).unwrap().replaces == Some(1)
        })
        .await;
    platform.servers().grant("flow-2");
    watch
        .until("Alby Hub again", |w| connected(w) == Some(1))
        .await;

    // Pasted, a new wallet.
    client.dispatch(Intent::DismissConnect);
    let uri = "nostr+walletconnect://b889ff5b1513b641e2a139f661a66136?relay=\
               wss%3A%2F%2Frelay.invalid&secret=71a8c14c";
    client.dispatch(Intent::ConnectWallet {
        how: ConnectHow::Pasted {
            uri: Secret::new(uri.to_owned()),
            wallet: None,
        },
        replaces: None,
    });
    watch.until("another", |w| connected(w) == Some(4)).await;
    assert_eq!(connect(&watch).unwrap().by, ConnectBy::Pasted);

    let lexe = LexeStartRequest { replaces: None };
    assert_eq!(
        sent::<LexeStartRequest>(&platform, "/v1/wallets/lexe/start"),
        [lexe]
    );
    let nwc = NwcStartRequest {
        wallet: WireNwcWallet::Alby,
        replaces: Some(1),
    };
    assert_eq!(
        sent::<NwcStartRequest>(&platform, "/v1/wallets/nwc/start"),
        [nwc]
    );
    let [pasted] = &sent::<NwcPasteRequest>(&platform, "/v1/wallets/nwc")[..]
    else {
        panic!("Not one paste");
    };
    assert_eq!((pasted.uri.as_str(), pasted.replaces), (uri, None));
    let servers = platform.servers();
    let ids = servers.methods.wallets.iter().map(|wallet| wallet.id);
    assert_eq!(ids.collect::<Vec<_>>(), [1, 2, 3, 4]);
}

/// A credit and a wallet's top-up that the version before several ways to
/// pay kept, with no methods and no wallet's id, show, and the top-up is
/// asked again as it was, by the wallet a request naming none means.
#[tokio::test]
async fn reads_what_the_version_before_kept() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    kept_until(&platform, "kept", |_| true).await;
    let account = *platform.servers().accounts.keys().next().unwrap();

    // As that version kept them.
    let kept = platform.load(Ctx::CREDIT.to_owned()).await.unwrap();
    let mut credit = serde_json::from_slice::<Value>(&kept.unwrap()).unwrap();
    credit.as_object_mut().unwrap().remove("methods");
    credit["wallet"].as_object_mut().unwrap().remove("id");
    let plan = credit["plan"].as_object_mut().unwrap();
    plan.remove("breaks_at");
    plan.remove("due");
    credit["balance_micro"] = json!(4_321_000);
    let key = "k".repeat(32);
    let top_up = json!({
        "account": account,
        "top_up": {
            "cents": 2_500,
            "method": "wallet",
            "idempotency_key": key,
        },
    });

    lock_unread(&client, &mut watch, &platform).await;
    for (name, kept) in [(Ctx::CREDIT, credit), (Ctx::TOP_UP, top_up)] {
        let kept = serde_json::to_vec(&kept).unwrap();
        platform
            .native
            .store(name.to_owned(), Some(kept))
            .await
            .unwrap();
    }
    unlock(&client);
    watch
        .until("the kept credit", shows_balance(4_321_000))
        .await;
    let credits = watch.credits.as_ref().unwrap();
    let wallet = credits.wallet.as_ref().map(|wallet| wallet.name.as_str());
    assert_eq!(wallet, Some("Lexe"));
    let none = MethodsView {
        card: None,
        wallets: Vec::new(),
        plan: None,
        top_up: None,
    };
    assert_eq!(credits.methods, none);

    platform.servers().hold_homes = false;
    let unconfirmed = PaymentState::Unconfirmed { cant_check: false };
    watch
        .until("unconfirmed", |w| payment(w) == Some(&unconfirmed))
        .await;
    client.dispatch(Intent::CheckPayment);
    watch.until("paid", paid).await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.wallet.as_deref(), Some("Lexe"));
    let [top_up] = &sent::<TopUpRequest>(&platform, "/v1/topups")[..] else {
        panic!("Not one top-up");
    };
    assert_eq!(top_up.idempotency_key.as_deref(), Some(key.as_str()));
    assert_eq!(top_up.wallet, None);
    assert_eq!(platform.servers().charges, 1);
}

/// A payment for the plan that the server refuses shows its words, and
/// has the credit read again: one refused for a card subscription too.
#[tokio::test]
async fn shows_a_refused_plan_payment() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    {
        let mut servers = platform.servers();
        servers.plan = Some(PlanStatus {
            state: PlanState::Lapsed,
            renews: false,
            allowance: None,
            ..active_plan(false)
        });
        servers.card_subscription = true;
    }
    sign_up(&client, &mut watch).await;
    watch.until("the credit", |w| w.credits.is_some()).await;
    let reads = platform.servers().homes_reads;
    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    let words = "A card subscription renews the plan";
    watch.until("refused", failed(words)).await;
    let read = |s: &Servers| s.homes_reads > reads;
    servers_hold(&platform, "the credit read", read).await;
    assert!(platform.servers().payments.is_empty());
}
