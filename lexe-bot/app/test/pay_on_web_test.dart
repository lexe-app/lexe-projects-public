// Where the app takes no payment, on iOS and in the stores' builds: the
// plan, the extra credits and the payment methods keep their facts, with no
// control that starts or arranges a payment, and what stands in their
// place, by the App Store's storefront on iOS; and that every other build
// keeps its own.

import 'dart:async' show Completer;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AllowanceView,
        BuyCreditsIntent,
        CardPayWith,
        ChargingPaymentState,
        ComebackView,
        CreditsAction,
        CreditsSummary,
        CreditsUpdate,
        CreditsView,
        DuePlanStanding,
        EndedCreditsPlan,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        ExpiredWalletStanding,
        FailedPortalView,
        NoPlanCreditsPlan,
        NormalCreditsStanding,
        OfferView,
        OpenPortalIntent,
        OutCreditsStanding,
        PayPlanIntent,
        PaymentDueCreditsPlan,
        PaymentState,
        PaymentView,
        PlanFailureView,
        PortalView,
        ReadOnlyWalletStanding,
        ReadyPortalView,
        RemoveWalletIntent,
        RenewsCreditsPlan,
        RetryPlanIntent,
        RevokedWalletStanding,
        SetRenewalIntent,
        StartingPaymentState,
        StartingPortalView,
        UnconfirmedPaymentState,
        UsdCreditsPlanPrice,
        WalletKind,
        WalletPayWith,
        WalletStanding,
        WhyOut;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits.dart'
    show dueCard, endNow, endedWords, extraAbout, headline, walletLines;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/places.dart' show Place, placesOf;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/store.dart' show FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show forStore, takesPayment;
import 'package:lexe_bot/widget/methods.dart' show MethodsPanel;
import 'package:lexe_bot/widget/payment.dart' show Callout, PaymentPanel;
import 'package:lexe_bot/widget/plan.dart' show PlanPanel, PlanWelcome;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_page_test.dart' show day, dayOf, paying;
import 'credit_views.dart';
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart' show RecordingLauncher, TestStore;
import 'plan_screen_test.dart' show limited, pumpApp, pumpPane, pumpPlan;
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

const planOnWeb = r"The plan is $25 a month on the web.";
const planElsewhere = "The plan can't be bought in this app.";
const creditsOnWeb = "Buy extra credits on the web.";
const creditsElsewhere = "Credits can't be bought in this app.";

/// The link to the web's credit page.
const onWeb = "Open app.lexe.bot";

final allowance = AllowanceView(
  size: "5,000",
  left: "3,000",
  percentUsed: 40,
  usedUp: false,
  resetsAt: day(2),
);

/// A Lexe wallet that can pay, and a Zeus one whose connection was revoked.
final lexe = walletView(1, kind: WalletKind.lexe, name: "My Lexe wallet");
final zeus = walletView(
  2,
  name: "Zeus",
  standing: const RevokedWalletStanding(why: "Revoked"),
  pays: false,
);

/// No plan and no payment method, with a card or a wallet to add.
CreditsView noPlan({OfferView offer = offerView, bool sellsPlan = false}) =>
    creditsView(
      WhyOut.noPlan,
      balanceMicro: 0,
      connectWallet: true,
      offer: offer,
      summary: CreditsSummary(
        left: 0,
        standing: const OutCreditsStanding(why: WhyOut.noPlan),
        action: sellsPlan ? CreditsAction.seePlan : CreditsAction.none,
        plan: const NoPlanCreditsPlan(),
        planPrice: UsdCreditsPlanPrice(amount: offer.planPrice),
        planWeeklyCredits: 5000,
        weeklyLeft: 0,
        saved: 0,
        owed: 0,
        computerSpent: false,
      ),
    );

/// An active plan that a Visa renews, unless not `renews`, with extra
/// credits left and two wallets connected, and Stripe's `portal` if open.
CreditsView active({
  bool renews = true,
  PortalView? portal,
  CreditsSummary? summary,
}) => creditsView(
  null,
  summary: summary,
  plan: activePlan(day(30), renews: renews, allowance: allowance),
  card: visa,
  wallets: [lexe, zeus],
  planWith: const CardPayWith(),
  connectWallet: true,
  addCard: false,
  portal: portal,
);

/// A plan whose payment from the Lexe wallet failed, and is tried again in
/// its grace, or is paused past it, with `payment` if one is under way.
CreditsView due({
  bool paused = false,
  PaymentView? payment,
  bool withSummary = false,
}) {
  final since = day(paused ? -3 : 0);
  return creditsView(
    paused ? WhyOut.lapsed : null,
    summary: withSummary
        ? creditSummary(
            plan: PaymentDueCreditsPlan(
              since: since,
              graceUntil: since + 86400,
              paused: paused,
              filesAt: day(42),
              failedPrice: r"$25",
            ),
            dailyCredits: null,
            standing: paused
                ? const OutCreditsStanding(why: WhyOut.lapsed)
                : const NormalCreditsStanding(),
          )
        : null,
    plan: duePlan(
      since,
      paused: paused,
      failure: PlanFailureView(
        at: since,
        wallet: lexe.name,
        price: r"$25",
        why: "Not enough balance",
        nextAttemptAt: day(1),
      ),
    ),
    card: visa,
    wallets: [lexe, zeus],
    planWith: const WalletPayWith(id: 1),
    connectWallet: true,
    addCard: false,
    payment: payment,
  );
}

/// A plan that ended as its renewal was turned off.
final ended = EndedPlanStanding(
  on_: day(-3),
  free: false,
  comeback: ComebackView(
    months: 1,
    price: r"$25",
    paidUntil: day(27),
    breaksAt: day(42),
  ),
);

CreditsSummary endedSummary({int saved = 0}) => creditSummary(
  left: 0,
  plan: EndedCreditsPlan(at: ended.on_, filesAt: ended.comeback.breaksAt),
  standing: const OutCreditsStanding(why: WhyOut.ended),
  dailyCredits: null,
  saved: saved,
);

/// `credits`, as the core says with `message` why it is out.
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

/// Opens the purchase and payment details of an account with no plan.
Future<TestStore> openNoPlanDetails(
  WidgetTester tester, {
  OfferView offer = offerView,
  bool sellsPlan = false,
  Server server = const FakeServer(),
}) async {
  final t = await openPage(
    tester,
    noPlan(offer: offer, sellsPlan: sellsPlan),
    server: server,
  );
  await tap(tester, "Plan details");
  await tap(tester, "Payment methods");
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

/// A chooser's list of how to pay.
final chooser = find.byType(RadioGroup<String>);

/// The renewal's switch.
final toggle = find.byType(Switch);

Future<void> tap(WidgetTester tester, String label) async {
  await tester.tap(find.text(label));
  await tester.pump();
}

/// Expects each of `lines` shown, once.
void says(Iterable<String> lines) {
  for (final line in lines) {
    expect(find.text(line), findsOneWidget, reason: line);
  }
}

/// Taps the one wallet's "Disconnect", then the confirmation's.
Future<void> disconnect(WidgetTester tester) async {
  await tap(tester, "Disconnect");
  await tester.pumpAndSettle();
  await tester.tap(find.text("Disconnect").last);
  await tester.pumpAndSettle();
}

/// Where the app takes no payment on `variant`: a wallet whose connection
/// was revoked or ended says so, with no way to connect it again, and
/// disconnects.
void statesEndedConnections(TargetPlatformVariant variant) {
  testWidgets("a revoked or ended wallet says so, with no way to connect it "
      "again, and disconnects", (tester) async {
    inStore(tester, "USA");
    final cases = <(WalletStanding, int?, List<String>)>[
      (
        const RevokedWalletStanding(why: "Revoked in Zeus"),
        null,
        [
          "This connection was revoked, so lexe.bot can't charge the wallet.",
          "Reason: Revoked in Zeus",
        ],
      ),
      (
        const ExpiredWalletStanding(),
        day(-2),
        ["This connection ended on ${date_format.formatDay(day(-2) * 1000)}."],
      ),
      (const ExpiredWalletStanding(), null, ["This connection has ended."]),
    ];
    for (final (standing, expiresAt, lines) in cases) {
      final zeus = walletView(
        2,
        name: "Zeus",
        expiresAt: expiresAt,
        standing: standing,
        pays: false,
      );
      final t = await openPage(
        tester,
        creditsView(
          null,
          plan: activePlan(day(30)),
          wallets: [zeus],
          planWith: const WalletPayWith(id: 2),
          connectWallet: true,
        ),
      );
      says(lines);
      final again = find.textContaining("connect the wallet again");
      expect(again, findsNothing, reason: "$standing");
      expect(find.text("Connect again"), findsNothing, reason: "$standing");
      final pays = buttons(tester).where((label) => label != onWeb);
      expect(pays, ["Disconnect"], reason: "$standing");

      // As it can't renew the plan, nothing is said of the plan ending.
      await tap(tester, "Disconnect");
      await tester.pumpAndSettle();
      says(["Disconnect Zeus?", "Revoke the connection in your wallet too."]);
      await tester.tap(find.text("Disconnect").last);
      await tester.pumpAndSettle();
      expect(t.dispatched, [const RemoveWalletIntent(id: 2)]);
    }
  }, variant: variant);
}

/// Where the app takes no payment on `variant`: a payment that "Retry
/// now" started, or Stripe's portal, already open as the page is drawn,
/// as nothing here can start either, shows with no control that pays.
void showsWhatIsUnderWay(TargetPlatformVariant variant) {
  testWidgets("a payment \"Retry now\" started shows on the plan's card, "
      "with no control that pays", (tester) async {
    inStore(tester, "USA");
    final t = await openPage(tester, due());
    final without = buttons(tester);
    expect(without, isNot(contains("Retry now")));
    placesOf(t.store).payment = (
      place: Place.retry,
      intent: const RetryPlanIntent(),
    );
    final cases = <(PaymentState, List<String>, List<String>)>[
      (const StartingPaymentState(), ["Starting…"], []),
      (const ChargingPaymentState(), ["Charging your wallet…"], []),
      (
        const UnconfirmedPaymentState(cantCheck: false),
        [
          "lexe.bot's server didn't respond, so this charge may or may not "
              "have gone through. Checking again never charges twice.",
        ],
        ["Check again", "Close"],
      ),
    ];
    for (final (state, lines, panel) in cases) {
      t.apply(
        CreditsUpdate(
          credits: due(payment: paying(state, wallet: lexe.name)),
        ),
      );
      await tester.pump();
      final shown = find.descendant(
        of: find.byType(Callout),
        matching: find.byType(PaymentPanel),
      );
      expect(shown, findsOneWidget, reason: "$state");
      says(lines);
      expect(buttons(tester, within: shown), panel, reason: "$state");
      // The page's other buttons as before, but for the web's link on the
      // plan's card, where one shows, which the payment stands in place of.
      final rest = [...buttons(tester)];
      for (final label in panel) {
        rest.remove(label);
      }
      expect(rest, [...without]..remove(onWeb), reason: "$state");
    }
  }, variant: variant);

  testWidgets("Stripe's portal shows under the card, and only opens or "
      "closes", (tester) async {
    inStore(tester, "USA");
    final t = await openPage(tester, active());
    final without = buttons(tester);
    expect(without, isNot(contains("Manage on Stripe")));
    const failed = ErrorView(kind: ErrorKind.other, message: "No portal");
    final cases = <(PortalView, List<String>, List<String>)>[
      (const StartingPortalView(), ["Opening Stripe…"], []),
      (
        const ReadyPortalView(url: "https://portal.invalid/"),
        [],
        ["Manage on Stripe", "Close"],
      ),
      (
        const FailedPortalView(error: failed),
        ["No portal"],
        ["Try again", "Close"],
      ),
    ];
    for (final (portal, lines, panel) in cases) {
      t.apply(CreditsUpdate(credits: active(portal: portal)));
      await tester.pump();
      final shown = find.descendant(
        of: find.byType(MethodsPanel),
        matching: find.byType(PaymentPanel),
      );
      expect(shown, findsOneWidget, reason: "$portal");
      says(lines);
      expect(buttons(tester, within: shown), panel, reason: "$portal");
      final rest = [...buttons(tester)];
      for (final label in panel) {
        rest.remove(label);
      }
      expect(rest, without, reason: "$portal");
    }

    // The link opens the portal, and "Try again" asks for it again.
    t.apply(
      CreditsUpdate(
        credits: active(
          portal: const ReadyPortalView(url: "https://portal.invalid/"),
        ),
      ),
    );
    await tester.pump();
    await tap(tester, "Manage on Stripe");
    final launcher = UrlLauncherPlatform.instance as RecordingLauncher;
    expect(launcher.opened, ["https://portal.invalid/"]);
    t.apply(
      CreditsUpdate(
        credits: active(portal: const FailedPortalView(error: failed)),
      ),
    );
    await tester.pump();
    t.dispatched.clear();
    await tap(tester, "Try again");
    expect(t.dispatched, [const OpenPortalIntent()]);
  }, variant: variant);
}

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("on iOS, the credit page", () {
    testWidgets("offers no plan and no method to add, but in the US store, "
        "the web's price and a link to its credit page", (tester) async {
      inStore(tester, "USA");
      final t = await openNoPlanDetails(tester);
      says([planOnWeb, "None yet."]);
      expect(buttons(tester), [onWeb]);
      expect(chooser, findsNothing);

      await tap(tester, onWeb);
      expect(launcher.opened, ["https://app.lexe.bot/credits"]);
      expect(t.dispatched, isEmpty);
    }, variant: ios);

    testWidgets("shows the plan's price a month and what it includes, but "
        "nothing of months free or of cancelling", (tester) async {
      inStore(tester, "USA");
      final offer = OfferView(
        planPrice: offerView.planPrice,
        allowance: offerView.allowance,
        weekly: offerView.weekly,
        topUpMinCents: offerView.topUpMinCents,
        topUpMin: offerView.topUpMin,
        topUpDefaultCents: offerView.topUpDefaultCents,
        topUpDefault: offerView.topUpDefault,
        topUpMaxCents: offerView.topUpMaxCents,
        topUpMax: offerView.topUpMax,
        lexeReadOnly: offerView.lexeReadOnly,
        planFreeMonths: 1,
      );
      await openNoPlanDetails(tester, offer: offer);
      expect(
        find.descendant(
          of: find.byType(PlanPanel),
          matching: find.text(r"$25 a month", findRichText: true),
        ),
        findsOneWidget,
      );
      says([
        "Your own cloud computer, storage included",
        "5,000 credits each week. We use these credits before your "
            "extra credits. Unused weekly credits don't roll over.",
      ]);
      expect(find.textContaining("months"), findsNothing);
      expect(find.textContaining("Cancel"), findsNothing);
    }, variant: ios);

    testWidgets("links to its own flavor's web", (tester) async {
      inStore(tester, "USA");
      const staging = RemoteServer("https://staging.lexe.bot", staging: true);
      await openNoPlanDetails(tester, server: staging);
      await tap(tester, "Open staging.lexe.bot");
      expect(launcher.opened, ["https://staging.lexe.bot/credits"]);
    }, variant: ios);

    testWidgets("says elsewhere that the plan can't be bought here, with no "
        "link", (tester) async {
      inStore(tester, "FRA");
      await openNoPlanDetails(tester);
      says([planElsewhere]);
      expect(find.text(planOnWeb), findsNothing);
      expect(buttons(tester), isEmpty);
    }, variant: ios);

    testWidgets("says so too when the storefront doesn't answer, once it "
        "has waited a second", (tester) async {
      storeKit(tester, () => Completer<String?>().future);
      await openNoPlanDetails(tester);
      expect(find.text(planElsewhere), findsNothing);
      await tester.pump(const Duration(seconds: 1));
      says([planElsewhere]);
      expect(buttons(tester), isEmpty);
    }, variant: ios);

    testWidgets("asks the storefront each time it opens", (tester) async {
      final asked = inStore(tester, "USA");
      await openNoPlanDetails(tester);
      await tester.pumpWidget(const SizedBox());
      await openNoPlanDetails(tester);
      expect(asked(), 2);
    }, variant: ios);

    testWidgets("an out summary gives the same reason in the store build", (
      tester,
    ) async {
      inStore(tester, "USA");
      await openPage(tester, limited(WhyOut.noPlan));
      says(["Out of credits", "You need a plan to start a chat."]);
    }, variant: ios);

    testWidgets("keeps an active plan's facts and its methods, and sells "
        "extra credits on the web", (tester) async {
      inStore(tester, "USA");
      final credits = active(
        summary: creditSummary(
          plan: RenewsCreditsPlan(at: day(30)),
          saved: 12345,
          dailyCredits: null,
        ),
      );
      await openPage(tester, credits);
      await tap(tester, "Manage plan");
      await tap(tester, "Payment methods");
      says([
        headline(credits),
        r"The plan is $25 a month, and includes 5,000 weekly credits.",
        "3,000 of 5,000 left",
        "12,345",
        extraAbout(credits)!,
        creditsOnWeb,
        "My Lexe wallet",
        ...walletLines(zeus),
      ]);
      // As the plan's method, and in the methods' list.
      expect(find.text(visa.name), findsNWidgets(2));
      expect(find.text(planOnWeb), findsNothing);
      expect(find.textContaining("connect the wallet again"), findsNothing);
      // Nothing to buy, change, add, manage, or connect again.
      expect(buttons(tester), [onWeb, "Disconnect", "Disconnect"]);
      expect(chooser, findsNothing);

      await tap(tester, onWeb);
      expect(launcher.opened, ["https://app.lexe.bot/credits"]);
    }, variant: ios);

    testWidgets("says elsewhere that extra credits can't be bought here", (
      tester,
    ) async {
      inStore(tester, "GBR");
      await openPage(tester, active());
      says([creditsElsewhere]);
      expect(buttons(tester), ["Disconnect", "Disconnect"]);
    }, variant: ios);

    testWidgets("turns an active plan's renewal off, and not on again", (
      tester,
    ) async {
      inStore(tester, "USA");
      final t = await openPage(tester, active());
      expect(tester.widget<Switch>(toggle).value, isTrue);
      await tester.tap(toggle);
      await tester.pump();
      expect(t.dispatched, [const SetRenewalIntent(renews: false)]);

      t.apply(CreditsUpdate(credits: active(renews: false)));
      await tester.pump();
      expect(toggle, findsNothing);
      says(["Renew automatically"]);
      // Its headline, and in the switch's place.
      expect(find.text("Ends on ${dayOf(day(30))}"), findsNWidgets(2));
      expect(buttons(tester), [onWeb, "Disconnect", "Disconnect"]);
    }, variant: ios);

    testWidgets("says what is due, why its payment failed and its next try, "
        "and leaves paying it to the web", (tester) async {
      inStore(tester, "USA");
      final credits = due(withSummary: true);
      final t = await openPage(tester, credits);
      await tap(tester, "Manage plan");
      await tap(tester, "Payment methods");
      final card = dueCard(
        (credits.plan!.standing as DuePlanStanding).due,
        tried: false,
      )!;
      says([
        headline(credits),
        card.heading,
        ...card.said,
        card.after,
        planOnWeb,
        creditsOnWeb,
      ]);
      expect(card.said, hasLength(2), reason: "why, and the next try");
      expect(buttons(tester), [onWeb, onWeb, "Disconnect", "Disconnect"]);

      // Its renewal turned off ends it, once confirmed.
      await tester.tap(toggle);
      await tester.pumpAndSettle();
      says([endNow.title, endNow.body]);
      expect(t.dispatched, isEmpty);
      await tap(tester, endNow.confirmLabel);
      expect(t.dispatched, [const SetRenewalIntent(renews: false)]);
    }, variant: ios);

    testWidgets("says nothing of renewal while due with nothing to pay it", (
      tester,
    ) async {
      inStore(tester, "USA");
      await openPage(
        tester,
        creditsView(
          null,
          plan: duePlan(day(0)),
          wallets: [zeus],
          planWith: const WalletPayWith(id: 2),
          connectWallet: true,
        ),
      );
      says(["Payment method", "The connection was revoked"]);
      expect(find.text("Renew automatically"), findsNothing);
      expect(toggle, findsNothing);
    }, variant: ios);

    testWidgets("says when a paused plan's computer goes, and not to pay by "
        "then", (tester) async {
      inStore(tester, "FRA");
      final credits = due(paused: true);
      await openPage(tester, credits);
      says([
        headline(credits),
        "Your agent can't run until the plan is paid. If the plan isn't paid "
            "by ${dayOf(day(42))}, Cloud's computer and files will be deleted, "
            "which can't be undone. Your chats won't be deleted.",
        planElsewhere,
        extraAbout(credits)!,
      ]);
      expect(find.textContaining("Pay by"), findsNothing);
      // Extra credits aren't sold while the plan is paused.
      expect(find.text(creditsElsewhere), findsNothing);
      expect(buttons(tester), ["Disconnect", "Disconnect"]);
    }, variant: ios);

    testWidgets("says when an ended plan's computer goes, and restarts it on "
        "the web", (tester) async {
      inStore(tester, "USA");
      final credits = creditsView(
        WhyOut.ended,
        plan: planView(ended),
        summary: endedSummary(saved: 12345),
        card: visa,
        connectWallet: true,
        addCard: false,
      );
      await openPage(tester, credits);
      await tap(tester, "Manage plan");
      await tap(tester, "Payment methods");
      final words = endedWords(ended);
      says([
        words.headline,
        words.why!,
        words.deleted,
        planOnWeb,
        extraAbout(credits)!,
        visa.name,
      ]);
      expect(buttons(tester), [onWeb]);
      expect(toggle, findsNothing);
    }, variant: ios);

    testWidgets("says that a Lexe wallet can't be charged, and disconnects "
        "it", (tester) async {
      inStore(tester, "USA");
      final readOnly = walletView(
        3,
        kind: WalletKind.lexe,
        name: "My Lexe wallet",
        standing: const ReadOnlyWalletStanding(),
        pays: false,
      );
      final t = await openPage(
        tester,
        creditsView(
          null,
          plan: activePlan(day(30), renews: false),
          wallets: [readOnly],
          planWith: const WalletPayWith(id: 3),
          connectWallet: true,
        ),
      );
      says(walletLines(readOnly));
      expect(find.textContaining("Choose a payment method"), findsNothing);
      expect(buttons(tester), [onWeb, "Disconnect"]);

      await disconnect(tester);
      expect(t.dispatched, [const RemoveWalletIntent(id: 3)]);
    }, variant: ios);
  });

  testWidgets("on iOS, free time that ends is detailed on the credit page", (
    tester,
  ) async {
    inStore(tester, "USA");
    final until = day(3);
    final free = creditsView(
      null,
      plan: activePlan(until, renews: false, free: true),
      connectWallet: true,
    );
    await pumpApp(tester, credits: free);
    expect(find.textContaining("Your free plan ends"), findsNothing);
    expect(find.textContaining("Add a payment method"), findsNothing);

    await openPage(tester, free);
    says(["Free until ${dayOf(until)}", "Ends on ${dayOf(until)}"]);
    expect(find.textContaining("Add a payment method"), findsNothing);
    expect(find.textContaining("Choose"), findsNothing);
    expect(buttons(tester), [onWeb]);
  }, variant: ios);

  group("on iOS, the plan above Chats", () {
    testWidgets("says what is wrong, and sells the plan on the web", (
      tester,
    ) async {
      inStore(tester, "USA");
      final t = await pumpPlan(tester, noPlan());
      await tester.pump();
      // The heading, as the credit line says there is no plan.
      says(["Plan", planOnWeb]);
      expect(find.text("Start your plan"), findsNothing);
      expect(buttons(tester, within: find.byType(PlanWelcome)), [onWeb]);
      await tap(tester, onWeb);
      expect(launcher.opened, ["https://app.lexe.bot/credits"]);
      expect(t.dispatched.whereType<PayPlanIntent>(), isEmpty);
    }, variant: ios);

    testWidgets("says that a plan lapsed, whether paused or ended", (
      tester,
    ) async {
      inStore(tester, "USA");
      for (final credits in [
        due(paused: true, withSummary: true),
        creditsView(
          WhyOut.ended,
          plan: planView(ended),
          summary: endedSummary(),
          connectWallet: true,
        ),
      ]) {
        await pumpPlan(tester, credits);
        await tester.pump();
        says(["Your plan has lapsed", planOnWeb]);
        expect(buttons(tester, within: find.byType(PlanWelcome)), [onWeb]);
        await tester.pumpWidget(const SizedBox());
      }
    }, variant: ios);

    testWidgets("shows a phone the line alone elsewhere, in the chats' place", (
      tester,
    ) async {
      inStore(tester, "DEU");
      await pumpApp(tester, credits: noPlan());
      await tester.pump();
      says(["Plan", planElsewhere]);
      expect(find.text("Start your plan"), findsNothing);
      expect(buttons(tester, within: find.byType(PlanWelcome)), isEmpty);
    }, variant: ios);

    testWidgets("leads to the credit page once out of credits, which says "
        "where they are bought", (tester) async {
      inStore(tester, "FRA");
      await pumpPane(tester, limited(WhyOut.usedUp));
      await tester.tap(find.text("See plan"));
      await tester.pumpAndSettle();
      expect(find.byType(CreditsPage), findsOneWidget);
      await tap(tester, "Plan details");
      expect(find.text("Buy extra credits"), findsNothing);
    }, variant: ios);
  });

  group("on iOS, a wallet's ended connection", () {
    statesEndedConnections(ios);
  });

  group("on iOS, what is under way", () {
    showsWhatIsUnderWay(ios);
  });

  group("in a store's build", () {
    setUp(() => forStore = true);
    tearDown(() => forStore = false);

    testWidgets("the app takes no payment", (tester) async {
      expect(takesPayment, isFalse);
    }, variant: stores);

    // StoreKit answers USA in each, so that a storefront read would show
    // the web's link.
    testWidgets("the credit page offers no plan to start or restart, says "
        "it can't be bought here, and asks no storefront", (tester) async {
      final asked = inStore(tester, "USA");
      for (final credits in [
        noPlan(),
        creditsView(
          WhyOut.ended,
          plan: planView(ended),
          summary: endedSummary(),
          connectWallet: true,
        ),
      ]) {
        await openPage(tester, credits);
        await tap(
          tester,
          credits.plan == null ? "Plan details" : "Manage plan",
        );
        await tester.pumpAndSettle();
        says([planElsewhere]);
        expect(find.textContaining("on the web"), findsNothing);
        expect(buttons(tester), isEmpty);
        expect(chooser, findsNothing);
        await tester.pumpWidget(const SizedBox());
      }
      expect(asked(), 0);
    }, variant: stores);

    testWidgets("an active plan's page keeps its facts and turning its "
        "renewal off, and says extra credits can't be bought here", (
      tester,
    ) async {
      final asked = inStore(tester, "USA");
      final t = await openPage(tester, active());
      says([creditsElsewhere, ...walletLines(zeus)]);
      expect(find.textContaining("connect the wallet again"), findsNothing);
      expect(buttons(tester), ["Disconnect", "Disconnect"]);
      await tester.tap(toggle);
      await tester.pump();
      expect(t.dispatched, [const SetRenewalIntent(renews: false)]);

      t.apply(CreditsUpdate(credits: active(renews: false)));
      await tester.pump();
      expect(toggle, findsNothing);
      expect(asked(), 0);
    }, variant: stores);

    testWidgets("free time that ends says only when", (tester) async {
      final until = day(3);
      final free = creditsView(
        null,
        plan: activePlan(until, renews: false, free: true),
        connectWallet: true,
      );
      await pumpApp(tester, credits: free);
      expect(find.textContaining("Your free plan ends"), findsNothing);
      await openPage(tester, free);
      says(["Free until ${dayOf(until)}", "Ends on ${dayOf(until)}"]);
      expect(find.textContaining("Add a payment method"), findsNothing);
    }, variant: stores);

    testWidgets("a paused plan says when its computer goes, and not to pay "
        "by then", (tester) async {
      await openPage(tester, due(paused: true));
      expect(
        find.textContaining("Cloud's computer and files will be deleted"),
        findsOneWidget,
      );
      expect(find.textContaining("Pay by"), findsNothing);
      says([planElsewhere]);
      expect(buttons(tester), ["Disconnect", "Disconnect"]);
    }, variant: stores);

    testWidgets("the plan where an account can't run without one says it "
        "can't be bought here", (tester) async {
      final asked = inStore(tester, "USA");
      await pumpPlan(tester, noPlan());
      await tester.pump();
      says(["Plan", planElsewhere]);
      expect(find.text("Start your plan"), findsNothing);
      expect(buttons(tester, within: find.byType(PlanWelcome)), isEmpty);
      expect(asked(), 0);
    }, variant: stores);

    statesEndedConnections(stores);
    showsWhatIsUnderWay(stores);
  });

  group("elsewhere, as ever", () {
    /// Nothing says that the web sells what the app does, as no storefront
    /// was `asked`.
    void sellsHere(int Function() asked) {
      expect(find.textContaining("on the web"), findsNothing);
      expect(find.textContaining("in this app"), findsNothing);
      expect(asked(), 0);
    }

    testWidgets("the credit page starts the plan by card or by a wallet to "
        "connect", (tester) async {
      final asked = inStore(tester, "USA");
      final t = await openNoPlanDetails(tester, sellsPlan: true);
      expect(buttons(tester), [
        "Start plan",
        "Start the plan",
        "Add a payment method",
      ]);

      await tap(tester, "Start the plan");
      for (final row in ["Add a card", "Connect a wallet"]) {
        expect(
          find.descendant(of: chooser, matching: find.text(row)),
          findsOneWidget,
        );
      }
      expect(buttons(tester), [
        "Start plan",
        "Continue to Stripe",
        "Cancel",
        "Add a payment method",
      ]);
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, [const PayPlanIntent(by: CardPayWith())]);

      await tap(tester, "Connect a wallet");
      expect(buttons(tester), [
        "Start plan",
        "Lexe",
        "Alby Go",
        "Zeus",
        "Primal",
        "Other wallet",
        "Cancel",
        "Add a payment method",
      ]);
      sellsHere(asked);
    }, variant: others);

    testWidgets("an active plan's page changes its method, buys extra "
        "credits, and manages its card on Stripe", (tester) async {
      final asked = inStore(tester, "USA");
      final t = await openPage(tester, active());
      expect(buttons(tester), [
        "Buy extra credits",
        "Change",
        "Disconnect",
        "Connect again",
        "Disconnect",
        "Manage on Stripe",
        "Add a payment method",
      ]);
      await tap(tester, "Buy extra credits");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, [
        const BuyCreditsIntent(cents: 2500, by: CardPayWith()),
      ]);
      sellsHere(asked);
    }, variant: others);

    testWidgets("a plan that is due is retried, and one that ended "
        "restarts", (tester) async {
      final asked = inStore(tester, "USA");
      await openPage(tester, due());
      says(["Retry now"]);
      await openPage(tester, creditsView(WhyOut.ended, plan: planView(ended)));
      says(["Restart the plan"]);
      sellsHere(asked);
    }, variant: others);

    testWidgets("a renewal that is off turns on again", (tester) async {
      final t = await openPage(tester, active(renews: false));
      expect(tester.widget<Switch>(toggle).value, isFalse);
      await tester.tap(toggle);
      expect(t.dispatched, [const SetRenewalIntent(renews: true)]);
    }, variant: others);

    testWidgets("the plan above Chats can be paid there", (tester) async {
      final asked = inStore(tester, "USA");
      await pumpPlan(tester, noPlan(sellsPlan: true));
      says(["Start your plan"]);
      final welcome = find.byType(PlanWelcome);
      expect(buttons(tester, within: welcome), ["Start the plan"]);
      await tap(tester, "Start the plan");
      expect(find.descendant(of: welcome, matching: chooser), findsOneWidget);
      expect(buttons(tester, within: welcome), [
        "Continue to Stripe",
        "Cancel",
      ]);
      sellsHere(asked);
    }, variant: others);
  });
}
