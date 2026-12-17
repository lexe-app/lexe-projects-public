// Where the app takes no payment, on iOS and in the stores' builds: what
// stands in each control that pays, by the App Store's storefront on iOS,
// and the lines that would ask to pay, which keep their facts alone; and
// every other build's screens as they were.

import 'dart:async' show Completer;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AllowanceView,
        CanView,
        CreditsUpdate,
        CreditsView,
        ExpiredWalletStanding,
        MethodsView,
        OfferView,
        PayMethod,
        PaymentPurpose,
        PlanAction,
        PlanCheckoutIntent,
        PlanRenewal,
        PlanState,
        PlanView,
        ReadyWalletStanding,
        RenewsBy,
        RevokedWalletStanding,
        SetRenewalIntent,
        TopUpIntent,
        WalletKind,
        WalletStanding,
        WalletView,
        WhyOut;
import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits.dart' show onWebLine;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, PlanPrompt;
import 'package:lexe_bot/store.dart' show FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show forStore, takesPayment;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fixtures.dart' show RecordingLauncher, TestStore;
import 'plan_screen_test.dart' show out, pumpApp, pumpPane;
import 'storefront_test.dart' show inStore, storeKit;

final ios = TargetPlatformVariant.only(TargetPlatform.iOS);

/// The platforms with a store's build: Google Play's, and the Mac App
/// Store's.
final stores = TargetPlatformVariant({
  TargetPlatform.android,
  TargetPlatform.macOS,
});

/// The platforms whose apps take payment, as they always have, but for
/// the stores' builds.
final others = TargetPlatformVariant({
  TargetPlatform.android,
  TargetPlatform.macOS,
  TargetPlatform.windows,
});

const offer = OfferView(
  planPrice: r"$25.00",
  allowance: "5,000 credits",
  topUpMinCents: 1000,
  topUpMin: r"$10",
  topUpDefaultCents: 2500,
  topUpDefault: r"$25",
  topUpMaxCents: 100000,
  topUpMax: r"$1,000",
  lexeReadOnly: false,
  planFreeMonths: 0,
  weekly: "5,000 subscription credits",
);

const planOnWeb = r"The plan is $25.00 a month on the web.";
const planElsewhere = "The plan can't be bought in this app.";
const creditsOnWeb = "Buy credits on the web.";
const creditsElsewhere = "Credits can't be bought in this app.";

/// An active plan that renews by card unless `renewal` or `renewsBy` says,
/// which a wallet may take over, with credits to add by card and a wallet
/// connected that stands as `standing`. Its paid months ended on Nov 18,
/// 2026.
CreditsView active({
  PlanRenewal renewal = PlanRenewal.renews,
  RenewsBy renewsBy = RenewsBy.card,
  WalletStanding standing = const ReadyWalletStanding(),
}) => CreditsView(
  balanceMicro: 12340000,
  balance: "12,340 credits",
  spendable: "15,340 credits",
  outOfCredit: false,
  plan: PlanView(
    name: "lexe.bot",
    state: PlanState.active,
    paidUntil: 1795046400,
    renewsBy: renewsBy,
    renewal: renewal,
    method: PayMethod.card,
    allowance: const AllowanceView(
      size: "5,000",
      left: "3,000",
      percentUsed: 40,
      usedUp: false,
      resetsAt: 1794700800,
    ),
    standing: ActivePlanStanding(until: 1795046400, renews: true, free: false),
  ),
  wallet: WalletView(
    kind: WalletKind.lexe,
    name: "My Lexe wallet",
    connectedAt: 1794700800,
    standing: standing,
    id: 1,
    pays: true,
  ),
  can: const CanView(
    plan: PlanAction.manage,
    planBy: [PayMethod.wallet],
    topUpBy: [PayMethod.card],
    connectWallet: true,
    addCard: false,
    invoice: false,
  ),
  offer: offer,
  methods: MethodsView(wallets: []),
);

/// No plan, to start by card or wallet, with wallets on.
const noPlan = CreditsView(
  balanceMicro: 0,
  balance: "0 credits",
  spendable: "0 credits",
  outOfCredit: true,
  whyOut: WhyOut.noPlan,
  whyOutMessage: "lexe.bot needs its plan to run. Start it to go on.",
  can: CanView(
    plan: PlanAction.start,
    planBy: [PayMethod.card, PayMethod.wallet],
    topUpBy: [],
    connectWallet: true,
    addCard: false,
    invoice: false,
  ),
  offer: offer,
  methods: MethodsView(wallets: []),
);

/// The credit page over `credits`, tall enough to build all of it, with
/// the storefront's answer drawn.
Future<TestStore> openPage(
  WidgetTester tester,
  CreditsView credits, {
  Server server = const FakeServer(),
}) async {
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore(server: server)
    ..signIn()
    ..apply(CreditsUpdate(credits: credits));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: CreditsPage(store: t.store),
    ),
  );
  await tester.pump();
  t.dispatched.clear();
  return t;
}

/// The label of each button shown, in order, or of those `within`.
List<String> buttons(WidgetTester tester, {Finder? within}) {
  final shown = find.bySubtype<ButtonStyleButton>();
  return [
    for (final text in tester.widgetList<Text>(
      find.descendant(
        of: within == null
            ? shown
            : find.descendant(of: within, matching: shown),
        matching: find.byType(Text),
      ),
    ))
      text.data!,
  ];
}

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  test("only iOS takes no payment", () {
    for (final platform in TargetPlatform.values) {
      debugDefaultTargetPlatformOverride = platform;
      expect(takesPayment, platform != TargetPlatform.iOS, reason: "$platform");
    }
    debugDefaultTargetPlatformOverride = null;
  });

  test("says what the web sells, or that this app doesn't", () {
    String line(PaymentPurpose purpose, {required bool linked}) =>
        onWebLine(purpose, offer, linked: linked);
    expect(line(PaymentPurpose.plan, linked: true), planOnWeb);
    expect(line(PaymentPurpose.topUp, linked: true), creditsOnWeb);
    expect(line(PaymentPurpose.plan, linked: false), planElsewhere);
    expect(line(PaymentPurpose.topUp, linked: false), creditsElsewhere);
  });

  group("on iOS, the credit page", () {
    testWidgets("offers no plan, but in the US store, the web's price and a "
        "link to its credit page", (tester) async {
      inStore(tester, "USA");
      final t = await openPage(tester, noPlan);
      expect(find.text(planOnWeb), findsOneWidget);
      expect(buttons(tester), ["Open app.lexe.bot"]);
      expect(find.text("BITCOIN WALLET"), findsNothing);

      await tester.tap(find.text("Open app.lexe.bot"));
      expect(launcher.opened, ["https://app.lexe.bot/credits"]);
      expect(t.dispatched, isEmpty);
    }, variant: ios);

    testWidgets("shows the plan's price a month and what it includes, but "
        "nothing of months free or of cancelling", (tester) async {
      inStore(tester, "USA");
      final free = CreditsView(
        balanceMicro: noPlan.balanceMicro,
        balance: noPlan.balance,
        spendable: noPlan.spendable,
        outOfCredit: true,
        whyOut: noPlan.whyOut,
        whyOutMessage: noPlan.whyOutMessage,
        can: noPlan.can,
        offer: OfferView(
          planPrice: offer.planPrice,
          allowance: offer.allowance,
          topUpMinCents: offer.topUpMinCents,
          topUpMin: offer.topUpMin,
          topUpDefaultCents: offer.topUpDefaultCents,
          topUpDefault: offer.topUpDefault,
          topUpMaxCents: offer.topUpMaxCents,
          topUpMax: offer.topUpMax,
          lexeReadOnly: offer.lexeReadOnly,
          planFreeMonths: 1,
          weekly: "5,000 subscription credits",
        ),
        methods: MethodsView(wallets: []),
      );
      await openPage(tester, free);
      expect(find.text(r"$25.00 a month", findRichText: true), findsOneWidget);
      expect(
        find.text("Your own cloud computer, storage included"),
        findsOneWidget,
      );
      expect(find.text("5,000 credits to use each week"), findsOneWidget);
      expect(find.textContaining("months"), findsNothing);
      expect(find.textContaining("Cancel"), findsNothing);
    }, variant: ios);

    testWidgets("links to its own flavor's web", (tester) async {
      inStore(tester, "USA");
      const staging = RemoteServer("https://staging.lexe.bot", staging: true);
      await openPage(tester, noPlan, server: staging);
      await tester.tap(find.text("Open staging.lexe.bot"));
      expect(launcher.opened, ["https://staging.lexe.bot/credits"]);
    }, variant: ios);

    testWidgets("says elsewhere that the plan can't be bought here, with no "
        "link", (tester) async {
      inStore(tester, "FRA");
      await openPage(tester, noPlan);
      expect(find.text(planElsewhere), findsOneWidget);
      expect(find.text(planOnWeb), findsNothing);
      expect(buttons(tester), isEmpty);
    }, variant: ios);

    testWidgets("says so too when the storefront doesn't answer, once it "
        "has waited a second", (tester) async {
      storeKit(tester, () => Completer<String?>().future);
      await openPage(tester, noPlan);
      expect(find.text(planElsewhere), findsNothing);
      await tester.pump(const Duration(seconds: 1));
      expect(find.text(planElsewhere), findsOneWidget);
      expect(buttons(tester), isEmpty);
    }, variant: ios);

    testWidgets("says what credits are for, and not to start a plan", (
      tester,
    ) async {
      inStore(tester, "USA");
      const said =
          "Credits are used to pay for chatting and your cloud computer.";
      for (final credits in [noPlan, out(WhyOut.lapsed)]) {
        await openPage(tester, credits);
        expect(find.text(said), findsOneWidget);
      }
    }, variant: ios);

    testWidgets("offers a lapsed plan on the web alone", (tester) async {
      inStore(tester, "USA");
      await openPage(tester, out(WhyOut.lapsed));
      expect(find.text(r"The plan is $25 a month on the web."), findsOneWidget);
      expect(buttons(tester), ["Open app.lexe.bot"]);
    }, variant: ios);

    testWidgets("keeps an active plan's facts and stopping its renewal, and "
        "sells credits on the web", (tester) async {
      inStore(tester, "USA");
      final t = await openPage(tester, active());
      expect(
        find.text(r"$25.00 a month, with 5,000 credits each week."),
        findsOne,
      );
      expect(find.text("This week's allowance"), findsOneWidget);
      expect(find.text("12,340 credits"), findsOneWidget);
      expect(find.text("My Lexe wallet"), findsOneWidget);
      expect(find.text(creditsOnWeb), findsOneWidget);
      expect(buttons(tester), [
        "Open app.lexe.bot",
        "Stop renewal",
        "Disconnect",
      ]);

      await tester.tap(find.text("Stop renewal"));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, "Stop renewal"));
      await tester.pumpAndSettle();
      expect(t.dispatched, [const SetRenewalIntent(renews: false)]);
    }, variant: ios);

    testWidgets("says elsewhere that credits can't be bought here", (
      tester,
    ) async {
      inStore(tester, "GBR");
      await openPage(tester, active());
      expect(find.text(creditsElsewhere), findsOneWidget);
      expect(buttons(tester), ["Stop renewal", "Disconnect"]);
    }, variant: ios);

    testWidgets("offers no renewal resumed", (tester) async {
      inStore(tester, "USA");
      await openPage(tester, active(renewal: PlanRenewal.ends));
      expect(find.textContaining("Ends on"), findsOneWidget);
      expect(buttons(tester), ["Open app.lexe.bot", "Disconnect"]);
    }, variant: ios);

    testWidgets("asks the storefront each time it opens", (tester) async {
      final asked = inStore(tester, "USA");
      await openPage(tester, noPlan);
      await tester.pumpWidget(const SizedBox());
      await openPage(tester, noPlan);
      expect(asked(), 2);
    }, variant: ios);
  });

  group("on iOS, the lines that would ask to pay", () {
    statesNoCallToPay(ios);
  });

  group("on iOS, the plan where an account can't run without one", () {
    testWidgets("names the plan, and sells it on the web", (tester) async {
      inStore(tester, "USA");
      final t = await pumpPane(tester, noPlan);
      await tester.pump();
      expect(find.text("Plan"), findsOneWidget);
      expect(find.text("Start your plan"), findsNothing);
      expect(find.text(planOnWeb), findsOneWidget);
      expect(buttons(tester, within: find.byType(PlanPrompt)), [
        "Open app.lexe.bot",
      ]);
      expect(find.text("Pay with Bitcoin instead"), findsNothing);
      await tester.tap(find.text("Open app.lexe.bot"));
      expect(launcher.opened, ["https://app.lexe.bot/credits"]);
      expect(t.dispatched.whereType<PlanCheckoutIntent>(), isEmpty);
    }, variant: ios);

    testWidgets("shows a phone the line alone elsewhere, in the chats' place", (
      tester,
    ) async {
      inStore(tester, "DEU");
      await pumpApp(tester, credits: noPlan);
      await tester.pump();
      // The heading, under the credit line that says "No plan".
      expect(find.text("Plan"), findsOneWidget);
      expect(find.text("No plan"), findsWidgets);
      expect(find.text("Start your plan"), findsNothing);
      expect(find.text(planElsewhere), findsOneWidget);
      expect(find.text("Start the plan"), findsNothing);
      expect(find.text("Pay with Bitcoin instead"), findsNothing);
    }, variant: ios);

    testWidgets("leads to the credit page once out of credit, which says "
        "where credits are bought", (tester) async {
      inStore(tester, "FRA");
      await pumpPane(tester, out(WhyOut.usedUp));
      await tester.tap(find.text("See your credit"));
      await tester.pumpAndSettle();
      expect(find.byType(CreditsPage), findsOneWidget);
      expect(find.text(creditsElsewhere), findsOneWidget);
      expect(find.text("Add credits"), findsNothing);
    }, variant: ios);
  });

  group("in a store's build", () {
    setUp(() => forStore = true);
    tearDown(() => forStore = false);

    testWidgets("the app takes no payment", (tester) async {
      expect(takesPayment, isFalse);
    }, variant: stores);

    // StoreKit answers USA in each, so that a storefront read would show
    // the web's link.
    testWidgets("the credit page offers no plan to start or come back to, "
        "says it can't be bought here, and asks no storefront", (tester) async {
      final asked = inStore(tester, "USA");
      for (final credits in [noPlan, out(WhyOut.lapsed)]) {
        await openPage(tester, credits);
        expect(find.text(planElsewhere), findsOneWidget);
        expect(find.textContaining("on the web"), findsNothing);
        expect(buttons(tester), isEmpty);
        expect(find.text("BITCOIN WALLET"), findsNothing);
      }
      expect(asked(), 0);
    }, variant: stores);

    testWidgets("an active plan's page keeps stopping its renewal, and says "
        "credits can't be bought here", (tester) async {
      final asked = inStore(tester, "USA");
      await openPage(tester, active());
      expect(find.text(creditsElsewhere), findsOneWidget);
      expect(buttons(tester), ["Stop renewal", "Disconnect"]);

      await openPage(tester, active(renewal: PlanRenewal.ends));
      expect(buttons(tester), ["Disconnect"]);
      expect(asked(), 0);
    }, variant: stores);

    statesNoCallToPay(stores);

    testWidgets("the plan where an account can't run without one says it "
        "can't be bought here, with no Bitcoin", (tester) async {
      final asked = inStore(tester, "USA");
      await pumpPane(tester, noPlan);
      await tester.pump();
      expect(find.text("Plan"), findsOneWidget);
      expect(find.text("Start your plan"), findsNothing);
      expect(find.text(planElsewhere), findsOneWidget);
      expect(buttons(tester, within: find.byType(PlanPrompt)), isEmpty);
      expect(find.text("Pay with Bitcoin instead"), findsNothing);
      expect(asked(), 0);
    }, variant: stores);
  });

  group("elsewhere, as ever", () {
    testWidgets("the credit page offers the plan by each method, and each "
        "wallet, and asks no storefront", (tester) async {
      final asked = inStore(tester, "USA");
      final t = await openPage(tester, noPlan);
      expect(buttons(tester), [
        "Start the plan",
        "Start the plan from wallet",
        "Lexe",
        "Alby Go",
        "Zeus",
        "Primal",
        "Other wallet",
      ]);
      await tester.tap(find.text("Start the plan"));
      expect(t.dispatched, [const PlanCheckoutIntent(method: PayMethod.card)]);
      expect(find.textContaining("can't be bought"), findsNothing);
      expect(find.textContaining("on the web"), findsNothing);
      expect(asked(), 0);
    }, variant: others);

    testWidgets("an active plan's page manages it on Stripe and adds "
        "credits", (tester) async {
      final asked = inStore(tester, "USA");
      final t = await openPage(tester, active());
      expect(buttons(tester), [
        "Add credits",
        "Manage on Stripe",
        "Renew from wallet instead",
        "Stop renewal",
        "Disconnect",
      ]);
      await tester.tap(find.text("Add credits"));
      await tester.pump();
      await tester.tap(find.text(r"Pay $25"));
      expect(t.dispatched, [
        const TopUpIntent(cents: 2500, method: PayMethod.card),
      ]);
      expect(asked(), 0);
    }, variant: others);

    testWidgets("a plan that ends resumes its renewal", (tester) async {
      await openPage(tester, active(renewal: PlanRenewal.ends));
      expect(buttons(tester).take(2), ["Add credits", "Resume renewal"]);
    }, variant: others);

    testWidgets("the plan asks to be started, and offers Bitcoin beside its "
        "buttons", (tester) async {
      final asked = inStore(tester, "USA");
      await pumpPane(tester, noPlan);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(buttons(tester, within: find.byType(PlanPrompt)), [
        "Start the plan",
        "Start the plan from wallet",
        "Pay with Bitcoin instead",
      ]);
      expect(asked(), 0);
    }, variant: others);
  });
}

/// Where the app takes no payment, on `variant`'s platforms: each line that
/// asks to pay elsewhere keeps its fact alone.
void statesNoCallToPay(TargetPlatformVariant variant) {
  String day(int at) => date_format.formatDay(at * 1000);

  testWidgets("a lapsed plan says until when its computer is kept, and not "
      "what paying would bring back", (tester) async {
    inStore(tester, "USA");
    await openPage(tester, out(WhyOut.lapsed));
    expect(find.text("The plan ended on ${day(1790000000)}."), findsOneWidget);
    expect(
      find.text(
        "Your computer and its files are kept until ${day(1793000000)}.",
      ),
      findsOneWidget,
    );
    expect(find.textContaining("Pay "), findsNothing);
  }, variant: variant);

  testWidgets("free time that ends soon says when, and not to add a "
      "card", (tester) async {
    inStore(tester, "USA");
    final today = DateTime.now();
    final ends = DateTime(today.year, today.month, today.day + 3, 12);
    final until = ends.millisecondsSinceEpoch ~/ 1000;
    final plan = PlanView(
      name: "lexe.bot",
      state: PlanState.active,
      paidUntil: until,
      method: PayMethod.comp,
      standing: ActivePlanStanding(until: until, renews: false, free: true),
    );
    final credits = CreditsView(
      balanceMicro: 0,
      balance: "0 credits",
      spendable: "5,000 credits",
      outOfCredit: false,
      plan: plan,
      can: const CanView(
        plan: PlanAction.addCard,
        planBy: [PayMethod.card],
        topUpBy: [],
        connectWallet: false,
        addCard: true,
        invoice: false,
      ),
      offer: offer,
      methods: const MethodsView(wallets: []),
    );
    await pumpApp(tester, credits: credits);
    expect(
      find.text("Your free time ends ${day(plan.paidUntil)}."),
      findsOneWidget,
    );
  }, variant: variant);

  testWidgets("a wallet's ended connection, and what disconnecting it does "
      "to the plan, ask for no payment", (tester) async {
    inStore(tester, "USA");
    const revoked = RevokedWalletStanding(why: "");
    await openPage(
      tester,
      active(renewsBy: RenewsBy.wallet, standing: revoked),
    );
    expect(
      find.text("This connection was revoked, so lexe.bot can't charge it."),
      findsOneWidget,
    );
    expect(find.text("The plan then ends at once."), findsOneWidget);

    await openPage(tester, active(standing: const ExpiredWalletStanding()));
    expect(find.text("This connection has ended."), findsOneWidget);
  }, variant: variant);
}
