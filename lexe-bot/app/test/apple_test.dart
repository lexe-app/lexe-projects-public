// Selling through Apple in the iOS app, with a fake App Store for StoreKit:
// Apple's prices and buttons, each purchase sent to lexe.bot and finished
// at Apple once lexe.bot's answer is final, Restore purchases, the plan while
// Apple renews it, and the delete screen's warning.

import 'package:app_rs_dart/ffi/app_rs.dart' show FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AppleOfferView,
        AppleOutcome,
        ApplePackView,
        AppleRenewal,
        CardPayWith,
        ComebackView,
        CreditsUpdate,
        CreditsView,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        OfferView,
        Pays,
        PlanView,
        RetryingPlanStanding,
        WhyOut;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app_store.dart' show FakeAppStore, FakeBuy;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/apple.dart' show ApplePurchases, appleSubscriptions;
import 'package:lexe_bot/credits.dart'
    show appStoreMethod, otherAccountLine, refusedLine, sandboxLine, unreadLine;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/route/delete_account.dart' show appleKeepsCharging;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_page_test.dart' show day, dayOf, until;
import 'credit_views.dart' show creditsView, visa;
import 'fake.dart' show startFake, untilShown;
import 'fixtures.dart' show RecordingLauncher, TestStore;
import 'pay_on_web_test.dart' show buttons, ios, says;
import 'storefront_test.dart' show inStore;

/// The account's token for Apple's purchases, the core fake's.
const token = "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b";
const planProduct = "bot.lexe.plan.monthly";
const pack10k = "bot.lexe.credit.10k";

/// The offer, which Apple sells too: the plan, and two packs.
const appleOffer = OfferView(
  planPrice: r"$25",
  allowance: "5,000 credits",
  weekly: "5,000 weekly credits",
  topUpMinCents: 1000,
  topUpMin: r"$10",
  topUpDefaultCents: 2500,
  topUpDefault: r"$25",
  topUpMaxCents: 100000,
  topUpMax: r"$1,000",
  lexeReadOnly: false,
  planFreeMonths: 0,
  searchPrice: "75 credits",
  apple: AppleOfferView(
    accountToken: token,
    planProduct: planProduct,
    packs: [
      ApplePackView(product: pack10k, credit: "10,000 credits"),
      ApplePackView(product: "bot.lexe.credit.25k", credit: "25,000 credits"),
    ],
  ),
);

/// No plan.
CreditsView none() =>
    creditsView(WhyOut.noPlan, balanceMicro: 0, offer: appleOffer);

/// A plan paid until [until], whose subscription at Apple stands as
/// `renewal`, which the Visa renews after if `card`. While Apple renews it,
/// the core says that it renews, with nothing picked here to pay.
CreditsView byApple(AppleRenewal? renewal, {bool card = false}) => creditsView(
  null,
  plan: PlanView(
    name: "lexe.bot",
    standing: ActivePlanStanding(
      until: until,
      renews: card || (renewal != null && renewal != AppleRenewal.ends),
      free: false,
    ),
    apple: renewal,
  ),
  card: card ? visa : null,
  planWith: card ? const CardPayWith() : null,
  addCard: !card,
  offer: appleOffer,
);

/// What a purchase that couldn't reach lexe.bot says.
const unsentLine =
    "Your purchase went through at the App Store. lexe.bot adds it once it "
    "can reach its server.";

const offline = FailedCallException(
  error: ErrorView(kind: ErrorKind.other, message: "Offline"),
);

/// The credit page over `credits`, in `country`'s store, with `appStore`
/// playing StoreKit, once it has answered.
Future<({TestStore t, FakeAppStore appStore})> openApple(
  WidgetTester tester,
  CreditsView credits, {
  FakeAppStore? appStore,
  String country = "CAN",
}) async {
  inStore(tester, country);
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(CreditsUpdate(credits: credits));
  appStore ??= FakeAppStore();
  ApplePurchases(t.store, appStore);
  addTearDown(t.store.close);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: CreditsPage(store: t.store),
    ),
  );
  await settle(tester);
  return (t: t, appStore: appStore);
}

/// Lets what the fake App Store and the test store answer at once arrive,
/// and draws it.
Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump();
}

Future<void> tap(WidgetTester tester, String label) async {
  await tester.ensureVisible(find.text(label));
  await tester.tap(find.text(label));
  await settle(tester);
}

/// Leaves the app and comes back to it.
Future<void> comeBack(WidgetTester tester) async {
  tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
  tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  await settle(tester);
}

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("Apple's prices", () {
    testWidgets("are the plan's, with Subscribe, and nothing of the web "
        "outside the US store", (tester) async {
      await openApple(tester, none());
      expect(find.text(r"$29.99 a month", findRichText: true), findsOneWidget);
      expect(find.textContaining(r"$25"), findsNothing);
      expect(buttons(tester), ["Subscribe", "Restore purchases"]);
    }, variant: ios);

    testWidgets("stand beside the web's, in the US store", (tester) async {
      await openApple(tester, none(), country: "USA");
      says([r"Or $25 a month on the web."]);
      expect(buttons(tester), [
        "Subscribe",
        "Open app.lexe.bot",
        "Restore purchases",
      ]);
    }, variant: ios);

    testWidgets("say when the App Store doesn't answer, and are asked again "
        "by Try again", (tester) async {
      final appStore = FakeAppStore(answers: false);
      await openApple(tester, none(), appStore: appStore);
      says(["The App Store didn't answer."]);
      expect(find.text("Subscribe"), findsNothing);

      appStore.answers = true;
      await tap(tester, "Try again");
      expect(find.text("Subscribe"), findsOneWidget);
    }, variant: ios);

    testWidgets("give way to a line when this Apple account can't buy", (
      tester,
    ) async {
      await openApple(tester, none(), appStore: FakeAppStore(canBuy: false));
      says(["Purchases are turned off on this device."]);
      expect(buttons(tester), ["Restore purchases"]);
    }, variant: ios);

    testWidgets("are the packs', once subscribed", (tester) async {
      await openApple(tester, byApple(AppleRenewal.renews));
      says(["10,000 credits", "25,000 credits"]);
      expect(buttons(tester), containsAll([r"$11.99", r"$29.99"]));
    }, variant: ios);
  });

  group("a purchase", () {
    testWidgets("of the plan goes to lexe.bot with the account's token, and "
        "is finished at Apple once lexe.bot answered", (tester) async {
      final (:t, :appStore) = await openApple(tester, none());
      await tap(tester, "Subscribe");
      expect(appStore.bought, [(product: planProduct, token: token)]);
      final bought = appStore.subscriptions.single;
      expect(t.sentApple, [
        [bought.jws],
      ]);
      expect(appStore.finished, [bought.id]);
      expect(appStore.pending, isEmpty);
    }, variant: ios);

    testWidgets("of the plan reaches the core's fake, which then has Apple "
        "renew the plan", (tester) async {
      inStore(tester, "CAN");
      tester.view.physicalSize =
          const Size(800, 3000) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final store = startFake("plan_none", pays: Pays.throughApple);
      final appStore = FakeAppStore();
      ApplePurchases(store, appStore);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: CreditsPage(store: store),
        ),
      );
      await untilShown(tester, find.text("Subscribe"));

      await tester.tap(find.text("Subscribe"));
      await untilShown(tester, find.text("Renews through the App Store."));
      expect(appStore.bought, [(product: planProduct, token: token)]);
      expect(appStore.finished, hasLength(1));
      expect(find.text(appStoreMethod), findsOneWidget);
      expect(find.text("Subscribe"), findsNothing);
    }, variant: ios);

    testWidgets("cancelled at Apple sends nothing and says nothing", (
      tester,
    ) async {
      final appStore = FakeAppStore(ends: FakeBuy.cancelled);
      final (:t, appStore: _) = await openApple(
        tester,
        none(),
        appStore: appStore,
      );
      await tap(tester, "Subscribe");
      expect(appStore.bought, hasLength(1));
      expect(t.sentApple, isEmpty);
      expect(buttons(tester), ["Subscribe", "Restore purchases"]);
    }, variant: ios);

    testWidgets("waiting for approval says so, then goes to lexe.bot once "
        "Apple approves it", (tester) async {
      final appStore = FakeAppStore(ends: FakeBuy.pending);
      final (:t, appStore: _) = await openApple(
        tester,
        none(),
        appStore: appStore,
      );
      await tap(tester, "Subscribe");
      const waiting =
          "Your purchase is waiting for approval, as from a parent or your "
          "bank. lexe.bot adds it once Apple approves it.";
      says([waiting]);
      expect(t.sentApple, isEmpty);

      appStore.approve();
      await settle(tester);
      expect(t.sentApple, hasLength(1));
      expect(appStore.finished, hasLength(1));
      expect(find.text(waiting), findsNothing);
    }, variant: ios);

    testWidgets("of a pack says what lexe.bot answered", (tester) async {
      final (:t, appStore: _) = await openApple(
        tester,
        byApple(AppleRenewal.renews),
      );
      const added = "10,000 credits were added.";
      final lines = {
        AppleOutcome.credited: added,
        AppleOutcome.already: added,
        AppleOutcome.otherAccount:
            "This purchase belongs to another lexe.bot account, so nothing "
            "was added here.",
        AppleOutcome.sandbox: sandboxLine,
        AppleOutcome.refused: refusedLine,
        AppleOutcome.unknown: "lexe.bot received the purchase.",
      };
      for (final MapEntry(key: outcome, value: line) in lines.entries) {
        t.answerApple = (transactions) async => [
          for (final _ in transactions) outcome,
        ];
        await tap(tester, r"$11.99");
        expect(find.text(line), findsOneWidget, reason: "$outcome");
      }
      expect(t.sentApple, hasLength(lines.length));
    }, variant: ios);

    testWidgets("that couldn't reach lexe.bot stays unfinished at Apple, "
        "and goes again on each return to the app", (tester) async {
      final (:t, :appStore) = await openApple(
        tester,
        byApple(AppleRenewal.renews),
      );
      final answer = t.answerApple;
      t.answerApple = (_) async => throw offline;
      await tap(tester, r"$11.99");
      says([unsentLine]);
      final unsent = appStore.pending.single;
      expect(appStore.finished, isEmpty);

      await comeBack(tester);
      expect(t.sentApple, hasLength(2));
      expect(appStore.finished, isEmpty);

      t.answerApple = answer;
      await comeBack(tester);
      expect(t.sentApple, [
        [unsent.jws],
        [unsent.jws],
        [unsent.jws],
      ]);
      expect(appStore.finished, [unsent.id]);
      says(["10,000 credits were added."]);
    }, variant: ios);

    testWidgets("answered with an outcome this version doesn't know stays "
        "unfinished at Apple, and goes again on the next return to the app", (
      tester,
    ) async {
      final (:t, :appStore) = await openApple(
        tester,
        byApple(AppleRenewal.renews),
      );
      final answer = t.answerApple;
      t.answerApple = (transactions) async => [
        for (final _ in transactions) AppleOutcome.unknown,
      ];
      await tap(tester, r"$11.99");
      says(["lexe.bot received the purchase."]);
      final unknown = appStore.pending.single;
      expect(appStore.finished, isEmpty);

      t.answerApple = answer;
      await comeBack(tester);
      expect(t.sentApple, [
        [unknown.jws],
        [unknown.jws],
      ]);
      expect(appStore.finished, [unknown.id]);
      says(["10,000 credits were added."]);
    }, variant: ios);

    testWidgets("of the plan that lexe.bot can't add yet says so, stays "
        "unfinished at Apple, and goes again on each return to the app", (
      tester,
    ) async {
      final (:t, :appStore) = await openApple(tester, none());
      final answer = t.answerApple;
      t.answerApple = (transactions) async => [
        for (final _ in transactions) AppleOutcome.unread,
      ];
      await tap(tester, "Subscribe");
      says([unreadLine]);
      final unread = appStore.pending.single;
      expect(appStore.finished, isEmpty);

      await comeBack(tester);
      says([unreadLine]);
      expect(appStore.finished, isEmpty);

      t.answerApple = answer;
      await comeBack(tester);
      expect(t.sentApple, [
        [unread.jws],
        [unread.jws],
        [unread.jws],
      ]);
      expect(appStore.finished, [unread.id]);
      expect(find.text(unreadLine), findsNothing);
    }, variant: ios);

    testWidgets("that couldn't reach lexe.bot goes first before the next "
        "purchase of its product, which StoreKit would refuse otherwise", (
      tester,
    ) async {
      final (:t, :appStore) = await openApple(
        tester,
        byApple(AppleRenewal.renews),
      );
      final answer = t.answerApple;
      t.answerApple = (_) async => throw offline;
      await tap(tester, r"$11.99");
      final unsent = appStore.pending.single;

      t.answerApple = answer;
      await tap(tester, r"$11.99");
      expect(t.sentApple, hasLength(3));
      expect(t.sentApple[1], [unsent.jws]);
      expect(appStore.bought, hasLength(2));
      expect(appStore.finished, [unsent.id, unsent.id + 1]);
      says(["10,000 credits were added."]);
    }, variant: ios);

    testWidgets("left unfinished by an earlier run goes as the account is "
        "unlocked, and not before", (tester) async {
      final appStore = FakeAppStore();
      final left = appStore.transaction(pack10k, token);
      appStore.pending.add(left);
      final t = TestStore();
      ApplePurchases(t.store, appStore);
      addTearDown(t.store.close);
      appStore.deliver(appStore.transaction(pack10k, token));
      await settle(tester);
      expect(t.sentApple, isEmpty);

      t
        ..signIn()
        ..apply(CreditsUpdate(credits: byApple(AppleRenewal.renews)));
      await settle(tester);
      expect(t.sentApple.single.first, left.jws);
      expect(t.sentApple.single, hasLength(2));
      expect(appStore.pending, isEmpty);
    }, variant: ios);
  });

  group("Restore purchases", () {
    testWidgets("says what it found of the Apple account's plan", (
      tester,
    ) async {
      final (:t, :appStore) = await openApple(tester, none());
      await tap(tester, "Restore purchases");
      expect(appStore.syncs, 1);
      expect(t.sentApple, isEmpty);
      says(["This Apple account has no lexe.bot subscription."]);

      // Apple writes the token in capitals.
      final plan = appStore.transaction(planProduct, token.toUpperCase());
      appStore.subscriptions.add(plan);
      await tap(tester, "Restore purchases");
      expect(t.sentApple, [
        [plan.jws],
      ]);
      says(["Your App Store subscription is linked to this account."]);
      expect(find.text("Subscribe"), findsOneWidget);

      t.answerApple = (_) async => throw offline;
      await tap(tester, "Restore purchases");
      says([
        "The App Store or lexe.bot couldn't be reached, so nothing was "
            "restored. Try again in a moment.",
      ]);

      t.answerApple = (_) async => [AppleOutcome.otherAccount];
      await tap(tester, "Restore purchases");
      says([otherAccountLine]);
    }, variant: ios);

    testWidgets("says when lexe.bot can't add the Apple account's plan yet, "
        "and leaves it unfinished", (tester) async {
      final (:t, :appStore) = await openApple(tester, none());
      final plan = appStore.transaction(planProduct, token);
      appStore.subscriptions.add(plan);
      t.answerApple = (_) async => [AppleOutcome.unread];
      await tap(tester, "Restore purchases");
      expect(t.sentApple, [
        [plan.jws],
      ]);
      says([unreadLine]);
      expect(appStore.finished, isEmpty);
    }, variant: ios);

    testWidgets("stays while the Apple account pays for another account's "
        "plan, which leaves no Subscribe", (tester) async {
      final appStore = FakeAppStore();
      final other = appStore.transaction(
        planProduct,
        "0d1e2f3a-4b5c-4d6e-8f7a-9b0c1d2e3f4a",
      );
      appStore.subscriptions.add(other);
      await openApple(tester, none(), appStore: appStore);
      says([
        "This Apple account already pays for another lexe.bot account's "
            "plan.",
      ]);
      expect(buttons(tester), ["Restore purchases"]);
    }, variant: ios);
  });

  group("the plan Apple renews", () {
    testWidgets("says so, with Apple's subscriptions to manage it", (
      tester,
    ) async {
      final (t: _, :appStore) = await openApple(
        tester,
        byApple(AppleRenewal.renews),
      );
      says([
        "Renews on ${dayOf(until)}",
        appStoreMethod,
        "Renews through the App Store.",
      ]);
      expect(find.byType(Switch), findsNothing);
      expect(find.text("Change"), findsNothing);
      expect(find.text("Subscribe"), findsNothing);

      await tap(tester, "Manage");
      expect(appStore.manages, 1);
      expect(launcher.opened, isEmpty);
    }, variant: ios);

    testWidgets("with its renewal off there, says when it ends, or that the "
        "Visa renews it after", (tester) async {
      final (:t, appStore: _) = await openApple(
        tester,
        byApple(AppleRenewal.ends),
      );
      // Its headline, and in the switch's place.
      expect(find.text("Ends on ${dayOf(until)}"), findsNWidgets(2));
      says(["Turn renewal back on in your App Store subscriptions.", "Manage"]);

      t.apply(CreditsUpdate(credits: byApple(AppleRenewal.ends, card: true)));
      await settle(tester);
      says([
        "Paid through Apple until ${dayOf(until)}. After that Visa ending "
            "in 4242 renews it.",
      ]);
      expect(find.text("Manage"), findsNothing);
      expect(find.text("Subscribe"), findsNothing);
    }, variant: ios);

    testWidgets("while Apple retries its charge, is paused, with where to "
        "fix it", (tester) async {
      final since = day(-3);
      final credits = creditsView(
        WhyOut.retrying,
        balanceMicro: 0,
        plan: PlanView(
          name: "lexe.bot",
          standing: RetryingPlanStanding(since: since, breaksAt: day(42)),
          apple: AppleRenewal.retrying,
        ),
        offer: appleOffer,
      );
      await openApple(tester, credits);
      says([
        "Paused since ${dayOf(since)}",
        "The App Store couldn't renew your plan.",
        "It is trying again. Check the payment method in your Apple account.",
        "Manage",
      ]);
      expect(find.text("Subscribe"), findsNothing);
    }, variant: ios);

    testWidgets(
      "elsewhere, opens Apple's page to manage it",
      (tester) async {
        tester.view.physicalSize =
            const Size(800, 3000) * tester.view.devicePixelRatio;
        addTearDown(tester.view.resetPhysicalSize);
        final t = TestStore()
          ..signIn()
          ..apply(CreditsUpdate(credits: byApple(AppleRenewal.renews)));
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: CreditsPage(store: t.store),
          ),
        );
        says([appStoreMethod, "Renews through the App Store."]);
        expect(find.text("Change"), findsNothing);
        expect(find.text("Restore purchases"), findsNothing);

        await tap(tester, "Manage");
        expect(launcher.opened, [appleSubscriptions]);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );
  });

  group("Subscribe", () {
    testWidgets("renews through Apple a plan that nothing renews, from the "
        "end of its months", (tester) async {
      await openApple(tester, byApple(null));
      says([
        "\$29.99 now pays for the month from ${dayOf(until)}, and the App "
            "Store renews it each month.",
      ]);
      expect(find.text("Subscribe"), findsOneWidget);
    }, variant: ios);

    testWidgets("restarts an ended plan from today", (tester) async {
      final credits = creditsView(
        WhyOut.ended,
        balanceMicro: 0,
        plan: PlanView(
          name: "lexe.bot",
          standing: EndedPlanStanding(
            on_: day(-3),
            free: false,
            comeback: ComebackView(
              months: 1,
              price: r"$25",
              paidUntil: day(27),
              breaksAt: day(42),
            ),
          ),
        ),
        offer: appleOffer,
      );
      await openApple(tester, credits);
      says([r"$29.99 pays for the plan from today."]);
      expect(find.text("Restart the plan"), findsOneWidget);
    }, variant: ios);
  });

  group("deleting the account", () {
    /// Settings over `credits`, then the delete screen opened from it.
    Future<FakeAppStore> openDelete(
      WidgetTester tester,
      CreditsView credits,
    ) async {
      tester.view.physicalSize =
          const Size(800, 3600) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()
        ..signIn()
        ..apply(CreditsUpdate(credits: credits));
      final appStore = FakeAppStore();
      ApplePurchases(t.store, appStore);
      addTearDown(t.store.close);
      await tester.pumpWidget(
        AppearanceScope(
          appearance: Appearance(ThemeMode.system),
          child: MaterialApp(
            theme: LxTheme.light(),
            home: SettingsPage(store: t.store, onChat: (_) {}),
          ),
        ),
      );
      await tester.tap(find.text("Delete account"));
      await tester.pumpAndSettle();
      return appStore;
    }

    testWidgets("warns that Apple keeps charging for the plan, with Apple's "
        "subscriptions to cancel it", (tester) async {
      final appStore = await openDelete(tester, byApple(AppleRenewal.renews));
      says([appleKeepsCharging]);
      await tap(tester, "Manage subscriptions");
      expect(appStore.manages, 1);
    }, variant: ios);

    testWidgets("doesn't warn once Apple's renewal is off", (tester) async {
      await openDelete(tester, byApple(AppleRenewal.ends));
      expect(find.text(appleKeepsCharging), findsNothing);
    }, variant: ios);
  });
}
