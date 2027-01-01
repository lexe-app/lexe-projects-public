// The words of the Credits page, whole on a phone at the largest text, in the
// app's font. These tests live apart from `credit_page_test.dart` because the
// font stays loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart';
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app_store.dart' show FakeAppStore;
import 'package:lexe_bot/apple.dart' show ApplePurchases;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'address_text_test.dart' show largest;
import 'apple_test.dart' show appleOffer;
import 'connection_words_test.dart' show splitWords;
import 'credit_page_test.dart' show day, failure, pricedModel, until;
import 'credit_views.dart';
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show phone;
import 'storefront_test.dart' show inStore;

/// Each kind of entry, with the longest words it may say.
final entries = [
  CreditEntryView(
    kind: CreditKind.payment,
    at: day(-2),
    day: false,
    micro: 0,
    paid: r"$25",
    period: PeriodView(from: day(-2), to: until),
  ),
  CreditEntryView(
    kind: CreditKind.topUp,
    at: day(-2),
    day: false,
    micro: 1,
    amount: "+1,000,000 credits",
    paid: r"$1,000",
    owed: "1,234 credits",
  ),
  CreditEntryView(
    kind: CreditKind.adjustment,
    at: day(-2),
    day: false,
    micro: 1,
    amount: "+1,000 credits",
    note: "Compensation for an interruption",
  ),
  for (final kind in [
    CreditKind.compute,
    CreditKind.models,
    CreditKind.webSearch,
    CreditKind.other,
  ])
    CreditEntryView(
      kind: kind,
      at: day(-2),
      day: true,
      micro: -1,
      amount: "−12,345 credits",
      from: const BothDrawnFrom(credits: "1,234 credits"),
    ),
];

final allowance = AllowanceView(
  size: "5,000",
  left: "3,515",
  percentUsed: 29,
  usedUp: false,
  resetsAt: day(2),
);

final wallets = [
  walletView(1),
  walletView(2, name: "Coinos", expiresAt: day(20)),
  walletView(
    3,
    standing: const RevokedWalletStanding(
      why: "Alby Hub no longer accepts charges",
    ),
  ),
];

/// An account at each place a plan may stand.
Map<String, CreditsView> accounts({OfferView offer = offerView}) {
  CreditsView account(
    CreditsPlan stands, {
    PlanView? plan,
    CreditsAction action = CreditsAction.buyCredits,
    PayWith? planWith = const WalletPayWith(id: 1),
  }) => creditsView(
    null,
    plan: plan,
    card: visa,
    wallets: wallets,
    connectWallet: true,
    invoice: true,
    offer: offer,
    planWith: planWith,
    summary: creditSummary(plan: stands, action: action, saved: 12345),
  );
  return {
    "renewing": account(
      RenewsCreditsPlan(at: until),
      plan: activePlan(until, allowance: allowance),
      planWith: const CardPayWith(),
    ),
    "ending": account(
      EndsCreditsPlan(at: until, filesAt: until),
      plan: activePlan(until, renews: false, allowance: allowance),
    ),
    "no method": account(
      RenewsCreditsPlan(at: until),
      plan: activePlan(until),
      planWith: null,
    ),
    "due": account(
      PaymentDueCreditsPlan(
        since: day(-3),
        graceUntil: until,
        paused: false,
        failedPrice: r"$25",
      ),
      plan: duePlan(day(-3), failure: failure, allowance: allowance),
      action: CreditsAction.reviewPayment,
    ),
    "none": account(
      const NoPlanCreditsPlan(),
      action: CreditsAction.seePlan,
      planWith: null,
    ),
  };
}

void main() {
  for (final size in const [Size(320, 568), Size(390, 844)]) {
    for (final scale in [1.0, largest]) {
      final window = "${size.width.round()} points and $scale×";

      /// Opens each row of each account's page, and what its buttons open.
      Future<void> check(
        WidgetTester tester,
        Map<String, CreditsView> accounts, {
        bool apple = false,
      }) async {
        final tall = Size(size.width, 20000);
        await phone(tester, size: tall);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        // Each line and the first place it shows.
        final split = <String, String>{};
        void look(String place) {
          for (final line in splitWords(tester, find.byType(CreditsPage))) {
            split.putIfAbsent(line, () => place);
          }
          expect(tester.takeException(), isNull, reason: place);
        }

        for (final MapEntry(key: name, value: credits) in accounts.entries) {
          final t = TestStore()..signIn();
          addTearDown(t.store.close);
          if (apple) ApplePurchases(t.store, FakeAppStore());
          t
            ..apply(CreditsUpdate(credits: credits))
            ..apply(const ModelsUpdate(models: [pricedModel]))
            ..apply(
              CreditHistoryUpdate(
                history: CreditHistoryView(
                  entries: entries,
                  more: true,
                  loading: false,
                ),
              ),
            );
          await tester.pumpWidget(
            MaterialApp(
              key: UniqueKey(),
              theme: LxTheme.light(),
              home: CreditsPage(store: t.store),
            ),
          );
          await tester.pumpAndSettle();
          look(name);
          for (final row in [
            "Manage plan",
            "Plan details",
            "Payment methods",
            "Model prices",
            "Activity",
            "Load more",
          ]) {
            final shown = find.text(row);
            if (shown.evaluate().isEmpty) continue;
            await tester.tap(shown);
            await tester.pumpAndSettle();
          }
          look("$name, rows open");
          for (final button in [
            "Change",
            "Choose",
            "Start the plan",
            "Buy extra credits",
            "Add a payment method",
          ]) {
            final shown = find.text(button);
            if (shown.evaluate().isEmpty) continue;
            await tester.tap(shown.first);
            await tester.pumpAndSettle();
            look("$name, $button");
          }
        }
        expect(split, isEmpty, reason: "$split");
      }

      testWidgets(
        "no line of Credits ends inside a word, at $window",
        (tester) => check(tester, accounts()),
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );

      testWidgets(
        "no line of Credits ends inside a word where Apple sells, at $window",
        (tester) {
          inStore(tester, "USA");
          return check(tester, accounts(offer: appleOffer), apple: true);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }
}
