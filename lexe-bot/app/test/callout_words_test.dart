// The words of the callouts that have a button, and the button's, on a phone
// at each text size, in the app's font. These tests live apart from the
// others because the font stays loaded.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AppleRenewal,
        CreditHistoryUpdate,
        CreditHistoryView,
        CreditsUpdate,
        ErrorKind,
        ErrorView,
        WeeklyCreditsRefill;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app_store.dart' show FakeAppStore;
import 'package:lexe_bot/apple.dart' show ApplePurchases;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/route/delete_account.dart'
    show appleKeepsCharging, confirmDeleteAccount;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/payment.dart' show Callout, CreditButton;

import 'apple_test.dart' show byApple;
import 'connection_words_test.dart' show splitWords;
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart' show TestStore;
import 'largest_text_test.dart' show expectPlaces, expectWithin, phones;
import 'phone_width_test.dart' show phone;
import 'simple_credit_screens_test.dart' show refillAt;
import 'text_scalers.dart' show scaledBy, scalers;

final callout = find.byType(Callout);
final button = find.descendant(
  of: callout,
  matching: find.byType(CreditButton),
);

/// An app of `home` with text at `scaler` on a phone of `size`, with `safe`
/// kept clear.
Future<void> show(
  WidgetTester tester,
  Widget home, {
  required (Size, FakeViewPadding) held,
  TextScaler scaler = TextScaler.noScaling,
}) async {
  await phone(tester, size: held.$1);
  tester.view.padding = held.$2;
  tester.view.viewPadding = held.$2;
  await tester.pumpWidget(
    MaterialApp(theme: LxTheme.light(), builder: scaledBy(scaler), home: home),
  );
}

/// "Delete your account" while Apple renews the plan.
Future<void> openDelete(
  WidgetTester tester, {
  required (Size, FakeViewPadding) held,
  TextScaler scaler = TextScaler.noScaling,
}) async {
  final t = TestStore()
    ..signIn()
    ..apply(CreditsUpdate(credits: byApple(AppleRenewal.renews)));
  ApplePurchases(t.store, FakeAppStore());
  addTearDown(t.store.close);
  late BuildContext context;
  await show(
    tester,
    Scaffold(
      body: Builder(
        builder: (at) {
          context = at;
          return const SizedBox.shrink();
        },
      ),
    ),
    held: held,
    scaler: scaler,
  );
  unawaited(confirmDeleteAccount(context, t.store));
  await tester.pumpAndSettle();
  expect(callout, findsOne);
}

/// Checks that the callout's words and its button's `label` are whole, and
/// no smaller than standard text.
void checkCallout(WidgetTester tester, String label) {
  expect(tester.takeException(), isNull);
  expect(splitWords(tester, callout), isEmpty);
  final shown = find.descendant(of: callout, matching: find.byType(RichText));
  for (final words in tester.renderObjectList<RenderParagraph>(shown)) {
    expect(words.textScaler.scale(14), greaterThanOrEqualTo(14));
  }
  expect(find.descendant(of: button, matching: find.text(label)), findsOne);
  expectWithin(tester.getRect(button), tester.getRect(callout));
}

void main() {
  final ios = TargetPlatformVariant.only(TargetPlatform.iOS);

  for (final held in phones.take(2)) {
    for (final MapEntry(key: size, value: scaler) in scalers.entries) {
      final where = "${held.$1.width.round()} points wide at $size";

      testWidgets("the warning that Apple keeps charging is whole, $where", (
        tester,
      ) async {
        await openDelete(tester, held: held, scaler: scaler);
        checkCallout(tester, "Manage subscriptions");
      }, variant: ios);

      testWidgets("the activity's error is whole, $where", (tester) async {
        final t = TestStore()
          ..signIn()
          ..apply(
            CreditsUpdate(
              credits: byApple(
                null,
                summary: creditSummary(
                  left: 15345,
                  refill: WeeklyCreditsRefill(at: refillAt),
                ),
              ),
            ),
          )
          ..apply(
            const CreditHistoryUpdate(
              history: CreditHistoryView(
                entries: [],
                more: false,
                loading: false,
                error: ErrorView(
                  kind: ErrorKind.network,
                  message: "Couldn't reach lexe.bot. Check your connection.",
                ),
              ),
            ),
          );
        addTearDown(t.store.close);
        await show(
          tester,
          CreditsPage(store: t.store),
          held: (Size(held.$1.width, 20000), held.$2),
          scaler: scaler,
        );
        await tester.pumpAndSettle();
        await tester.tap(find.text("Activity"));
        await tester.pumpAndSettle();
        expect(callout, findsOne);
        checkCallout(tester, "Try again");
      }, variant: ios);
    }
  }

  for (final (i, places) in const <(int, List<Rect>)>[
    (
      0,
      [
        Rect.fromLTRB(64, 136, 326, 278),
        Rect.fromLTRB(103, 149, 306.8, 209),
        Rect.fromLTRB(103, 217, 275.4, 265),
      ],
    ),
    (
      1,
      [
        Rect.fromLTRB(64, 134, 256, 336),
        Rect.fromLTRB(103, 147, 206.7, 267),
        Rect.fromLTRB(103, 275, 243, 323),
      ],
    ),
  ]) {
    testWidgets("at standard text the warning stays where it was, "
        "${phones[i].$1.width.round()} points wide", (tester) async {
      await openDelete(tester, held: phones[i]);
      final parts = [callout, find.text(appleKeepsCharging), button];
      expectPlaces(tester, [
        for (final (i, place) in places.indexed) (parts[i], place),
      ]);
    }, variant: ios);
  }
}
