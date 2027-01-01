// The Credits page on a phone: its amount form over the keyboard, the room
// its rows end in, and its buttons, as text grows. These tests live apart from
// `credit_page_test.dart` because the app's font stays loaded.

import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        BuyCreditsIntent,
        CardPayWith,
        CreditEntryView,
        CreditHistoryUpdate,
        CreditHistoryView,
        CreditKind,
        CreditsAction,
        CreditsView,
        ModelsUpdate,
        NoPlanCreditsPlan,
        PaymentDueCreditsPlan,
        RenewsCreditsPlan,
        WalletPayWith,
        dollarWords,
        topUpCreditWords;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme, Space;
import 'package:lexe_bot/widget/chooser.dart' show Chooser;
import 'package:lexe_bot/widget/payment.dart' show CreditButton, Look, rowEnd;

import 'address_text_test.dart' show largest;
import 'credit_page_test.dart'
    show day, entry, openPage, pricedModel, show, subscribed, tap, until;
import 'credit_views.dart';
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show phone;

void main() {
  /// An active plan, paid by Alby Hub, with a Visa, and invoices taken.
  CreditsView credits() =>
      subscribed(activePlan(until), wallets: [walletView(1)], invoice: true);

  TextField amount(WidgetTester tester) =>
      tester.widget<TextField>(find.byType(TextField));

  /// The page on a phone of `size` with text at `scale`, its form opened
  /// and its keyboard up, `keyboard` high.
  Future<TestStore> openForm(
    WidgetTester tester, {
    required Size size,
    required double scale,
    required double keyboard,
    required CreditsView credits,
    double safe = 0,
  }) async {
    await phone(tester, size: size);
    tester.view.viewPadding = FakeViewPadding(bottom: safe);
    tester.view.padding = FakeViewPadding(bottom: safe);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final t = await openPage(tester, credits, size: size);
    const label = "Buy extra credits";
    if (credits.summary != null && find.text(label).evaluate().isEmpty) {
      final manage = find.text("Manage plan");
      await tester.ensureVisible(manage);
      await tester.pump();
      await tap(tester, "Manage plan");
    }
    await tester.ensureVisible(find.text(label));
    await tester.pump();
    await tap(tester, label);
    // The keyboard rises over a few frames.
    for (final part in [0.3, 0.7, 1.0]) {
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard * part);
      await tester.pump(const Duration(milliseconds: 16));
    }
    await tester.pumpAndSettle();
    return t;
  }

  /// Presses the done key, and the keyboard, `keyboard` high, goes.
  Future<void> done(WidgetTester tester, double keyboard) async {
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(amount(tester).focusNode!.hasFocus, isFalse);
    for (final part in [0.5, 0.0]) {
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard * part);
      await tester.pump(const Duration(milliseconds: 16));
    }
    await tester.pumpAndSettle();
  }

  /// That `finder` lies whole between the app bar and `bottom`.
  void shows(WidgetTester tester, Finder finder, double bottom) {
    final rect = tester.getRect(finder);
    final bar = tester.getRect(find.byType(AppBar));
    expect(rect.top, greaterThanOrEqualTo(bar.bottom));
    expect(rect.bottom, lessThanOrEqualTo(bottom));
  }

  final paid = RenewsCreditsPlan(at: until);
  final grace = PaymentDueCreditsPlan(
    since: until,
    graceUntil: until,
    paused: false,
    failedPrice: r"$25",
  );
  for (final (name, credits) in [
    (
      "the overview",
      creditsView(
        null,
        plan: activePlan(until),
        card: visa,
        wallets: [walletView(1)],
        connectWallet: true,
        invoice: true,
        planWith: const WalletPayWith(id: 1),
        summary: creditSummary(plan: paid, action: CreditsAction.buyCredits),
      ),
    ),
    (
      "Manage plan",
      creditsView(
        null,
        plan: duePlan(day(-3)),
        card: visa,
        wallets: [walletView(1)],
        connectWallet: true,
        invoice: true,
        planWith: const WalletPayWith(id: 1),
        summary: creditSummary(
          plan: grace,
          action: CreditsAction.reviewPayment,
        ),
      ),
    ),
    ("the plan's panel", credits()),
  ]) {
    for (final (size, keyboard) in const [
      (Size(411, 914), 292.0),
      (Size(320, 568), 346.0),
    ]) {
      for (final scale in [1.0, 3.12]) {
        testWidgets(
          "the form in $name leads from the amount to the button that "
          "pays at $size and $scale text",
          (tester) async {
            final t = await openForm(
              tester,
              size: size,
              scale: scale,
              keyboard: keyboard,
              credits: credits,
            );
            final field = find.widgetWithText(TextField, "Amount");
            final typed = find.descendant(
              of: field,
              matching: find.byType(EditableText),
            );
            final over = size.height - keyboard;
            expect(amount(tester).focusNode!.hasFocus, isTrue);
            shows(tester, typed, over);
            if (scale == 1) {
              shows(tester, find.text(topUpCreditWords(cents: 2500)), over);
            }

            await tester.enterText(field, "40");
            await done(tester, keyboard);

            // The done key starts no payment.
            expect(t.dispatched.whereType<BuyCreditsIntent>(), isEmpty);
            final price = dollarWords(cents: 4000);
            final pay = find.widgetWithText(
              FilledButton,
              "Pay $price with Alby Hub",
            );
            expect(pay.hitTestable(), findsOne);
            shows(tester, pay, size.height);
            if (scale == 1 && size.height > 600) {
              shows(tester, typed, size.height);
              shows(
                tester,
                find.text(topUpCreditWords(cents: 4000)),
                size.height,
              );
            }

            await tester.tap(pay);
            expect(t.dispatched.whereType<BuyCreditsIntent>(), const [
              BuyCreditsIntent(cents: 4000, by: WalletPayWith(id: 1)),
            ]);
          },
          variant: TargetPlatformVariant.only(TargetPlatform.android),
        );
      }
    }
  }

  /// The overview's or, with a payment overdue, Manage plan's form, which
  /// starts on the Visa, or on a wallet.
  CreditsView formCredits({required bool overdue, required bool wallet}) =>
      creditsView(
        null,
        plan: overdue ? duePlan(day(-3)) : activePlan(until),
        card: visa,
        wallets: [
          walletView(1),
          walletView(2, name: "Coinos"),
        ],
        connectWallet: true,
        invoice: true,
        planWith: wallet ? const WalletPayWith(id: 2) : const CardPayWith(),
        summary: creditSummary(
          plan: overdue ? grace : paid,
          action: overdue
              ? CreditsAction.reviewPayment
              : CreditsAction.buyCredits,
        ),
      );

  const phones = [
    (Size(411, 914), 1.0),
    (Size(411, 914), 2.0),
    (Size(320, 640), 1.0),
    (Size(320, 640), 2.0),
    (Size(390, 844), largest),
    (Size(320, 568), largest),
  ];
  final pay = find.descendant(
    of: find.byType(Chooser),
    matching: find.byType(FilledButton),
  );
  final cancel = find.widgetWithText(TextButton, "Cancel");

  for (final (size, scale) in phones) {
    for (final overdue in [false, true]) {
      for (final wallet in [false, true]) {
        testWidgets("the done key leads to the button that pays and Cancel, in "
            "${overdue ? "Manage plan" : "the overview"} by "
            "${wallet ? "Coinos" : "card"} at $size and $scale text", (
          tester,
        ) async {
          const safe = 24.0;
          await openForm(
            tester,
            size: size,
            scale: scale,
            keyboard: 300,
            credits: formCredits(overdue: overdue, wallet: wallet),
            safe: safe,
          );
          await done(tester, 300);
          expect(
            find.descendant(
              of: pay,
              matching: find.textContaining(wallet ? "Coinos" : "Stripe"),
            ),
            findsOne,
          );
          shows(tester, pay, size.height - safe);
          shows(tester, cancel, size.height - safe);
        }, variant: TargetPlatformVariant.only(TargetPlatform.android));
      }
    }
  }

  for (final (size, scale) in phones) {
    for (final overdue in [false, true]) {
      testWidgets(
        "the amount and its label show whole over the keyboard, in "
        "${overdue ? "Manage plan" : "the overview"} at $size and $scale text",
        (tester) async {
          await openForm(
            tester,
            size: size,
            scale: scale,
            keyboard: 300,
            credits: formCredits(overdue: overdue, wallet: true),
            safe: 24,
          );
          final over = size.height - 300;
          final label = find.text("Amount");
          final typed = find.byType(EditableText);
          final buys = find.text(topUpCreditWords(cents: 2500));
          shows(tester, label, over);
          shows(tester, typed, over);

          // What it buys gives way only where there is no room for it.
          final form = tester
              .getRect(label)
              .expandToInclude(tester.getRect(buys));
          final bar = tester.getRect(find.byType(AppBar));
          if (form.height <= over - bar.bottom) shows(tester, buys, over);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
  }

  testWidgets(
    "the button that pays wins over Cancel on a page too short for both",
    (tester) async {
      const size = Size(320, 300);
      const safe = 24.0;
      await openForm(
        tester,
        size: size,
        scale: largest,
        keyboard: 150,
        credits: formCredits(overdue: false, wallet: true),
        safe: safe,
      );
      await done(tester, 150);
      shows(tester, pay, size.height - safe);
      expect(tester.getRect(cancel).bottom, greaterThan(size.height - safe));

      await tester.drag(find.byType(ListView), const Offset(0, -100));
      await tester.pumpAndSettle();
      shows(tester, cancel, size.height - safe);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  testWidgets(
    "the done key keeps to an amount out of range",
    (tester) async {
      const size = Size(320, 568);
      final t = await openForm(
        tester,
        size: size,
        scale: 1,
        keyboard: 346,
        credits: credits(),
      );
      await tester.enterText(find.byType(TextField), "5");
      await tester.testTextInput.receiveAction(TextInputAction.done);
      tester.view.viewInsets = FakeViewPadding.zero;
      await tester.pumpAndSettle();
      expect(find.byType(EditableText).hitTestable(), findsOne);
      expect(t.dispatched.whereType<BuyCreditsIntent>(), isEmpty);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  /// Opens the row `label` and gives the room from the lowest thing it draws
  /// to the divider under it.
  Future<double> roomUnder(WidgetTester tester, String label) async {
    await tap(tester, label);
    await tester.pumpAndSettle();
    final row = find
        .ancestor(of: find.text(label), matching: find.byType(Column))
        .first;
    // A button's face is its `Material`, less than its tap target.
    final drawn = find.descendant(
      of: row,
      matching: find.byWidgetPredicate(
        (widget) =>
            widget is RichText ||
            widget is Switch ||
            (widget is Material && widget.textStyle != null),
      ),
    );
    final divider = find.descendant(of: row, matching: find.byType(Divider));
    final bottoms = [
      for (final element in drawn.evaluate())
        tester.getRect(find.byWidget(element.widget)).bottom,
    ];
    return tester.getRect(divider.last).top - bottoms.reduce(math.max);
  }

  for (final scale in [1.0, 3.12]) {
    testWidgets(
      "each open row ends in the same room at $scale text",
      (tester) async {
        await phone(tester, size: const Size(390, 12000));
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final summary = creditSummary(plan: RenewsCreditsPlan(at: until));
        final credits = subscribed(activePlan(until), summary: summary);
        final t = await openPage(tester, credits, size: const Size(390, 12000));
        void read(List<CreditEntryView> entries, {bool more = false}) =>
            t.apply(
              CreditHistoryUpdate(
                history: CreditHistoryView(
                  entries: entries,
                  more: more,
                  loading: false,
                ),
              ),
            );
        t.apply(const ModelsUpdate(models: [pricedModel]));
        read([entry(CreditKind.compute)], more: true);
        await tester.pump();
        expect(await roomUnder(tester, "Payment methods"), rowEnd);
        expect(await roomUnder(tester, "Model prices"), rowEnd);
        expect(await roomUnder(tester, "Activity"), rowEnd);
        expect(find.text("Load more"), findsOne);
        // The switch is as tall as a tap wants, a little past the words.
        expect(await roomUnder(tester, "Manage plan"), rowEnd);

        // What each ends in otherwise.
        await tap(tester, "Activity");
        for (final entries in [
          <CreditEntryView>[],
          [entry(CreditKind.compute)],
        ]) {
          read(entries);
          await tester.pump();
          expect(await roomUnder(tester, "Activity"), rowEnd);
          await tap(tester, "Activity");
        }
        await tap(tester, "Payment methods");
        for (final methods in [
          // A wallet's button, then no methods.
          creditsView(
            null,
            addCard: false,
            wallets: [walletView(1)],
            summary: summary,
          ),
          creditsView(null, addCard: false, summary: summary),
        ]) {
          await show(tester, t, methods);
          expect(await roomUnder(tester, "Payment methods"), rowEnd);
          await tap(tester, "Payment methods");
        }
        await tap(tester, "Manage plan");
        await show(tester, t, creditsView(null, summary: creditSummary()));
        expect(await roomUnder(tester, "Plan details"), rowEnd);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }

  for (final (small, height) in const [(false, 44.0), (true, 32.0)]) {
    testWidgets(
      "a ${small ? "small" : "full"} button keeps its height, and room around "
      "its label as text grows",
      (tester) async {
        await phone(tester, size: const Size(320, 640));
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        for (final look in Look.values) {
          for (final (scale, icon) in const [
            (1.0, null),
            (1.0, Icons.add),
            (1.5, null),
            (2.0, null),
            (3.12, null),
          ]) {
            // No small button has an icon.
            if (small && icon != null) continue;
            tester.platformDispatcher.textScaleFactorTestValue = scale;
            await tester.pumpWidget(
              MaterialApp(
                theme: LxTheme.light(),
                home: Scaffold(
                  body: Center(
                    child: CreditButton(
                      label: "Buy extra credits",
                      onPressed: () {},
                      look: look,
                      small: small,
                      icon: icon,
                    ),
                  ),
                ),
              ),
            );
            final face = tester.getRect(
              find.descendant(
                of: find.byType(CreditButton),
                matching: find.byType(Material),
              ),
            );
            final label = tester.getRect(find.text("Buy extra credits"));
            if (scale == 1) expect(face.height, height);
            final least = small ? Space.s200 : Space.s300;
            expect(label.top - face.top, greaterThanOrEqualTo(least));
            expect(face.bottom - label.bottom, greaterThanOrEqualTo(least));
          }
        }
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }

  testWidgets(
    "the overview's buttons keep clear of the text over them at the largest "
    "size",
    (tester) async {
      await phone(tester, size: const Size(390, 6000));
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      for (final (plan, action, label) in [
        (const NoPlanCreditsPlan(), CreditsAction.seePlan, "Start plan"),
        (
          PaymentDueCreditsPlan(
            since: until,
            graceUntil: until,
            paused: false,
            failedPrice: r"$25",
          ),
          CreditsAction.reviewPayment,
          "Review payment",
        ),
        (
          RenewsCreditsPlan(at: until),
          CreditsAction.buyCredits,
          "Buy extra credits",
        ),
      ]) {
        await openPage(
          tester,
          creditsView(
            null,
            plan: activePlan(until),
            summary: creditSummary(plan: plan, action: action, saved: 12345),
          ),
          size: const Size(390, 6000),
        );
        final button = find.widgetWithText(CreditButton, label);
        final face = tester.getRect(
          find.descendant(of: button, matching: find.byType(Material)),
        );
        final over = [
          for (final text in find.byType(RichText).evaluate())
            tester.getRect(find.byWidget(text.widget)).bottom,
        ].where((bottom) => bottom <= face.top);
        expect(
          face.top - over.reduce(math.max),
          greaterThanOrEqualTo(Space.s200),
        );
      }
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
