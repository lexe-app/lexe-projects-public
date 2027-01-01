// Notices over the chat, in the app's font. These tests live apart from the
// others because the font stays loaded.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, openCredits;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/credit_status.dart' show CreditStatus;

import 'fixtures.dart' show TestStore, replyBlock, userBlock;
import 'phone_width_test.dart' show phone;
import 'settings_fixture.dart' show overviewSettings;

/// The app with a chat open, in a window of `size` with its text at `scale`.
Future<TestStore> openChat(
  WidgetTester tester, {
  required Size size,
  double scale = 1.0,
}) async {
  await phone(tester, size: size);
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pumpAndSettle();

  final tile = find.byType(ChatTile).first;
  await tester.ensureVisible(tile);
  await tester.pumpAndSettle();
  await tester.tap(tile);
  t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
  await tester.pumpAndSettle();
  return t;
}

/// Shows an error, and returns where its notice is drawn.
Future<Rect> notice(WidgetTester tester, TestStore t) async {
  t.apply(
    const rs.ErrorUpdate(
      error: rs.ErrorView(
        kind: rs.ErrorKind.other,
        message: "Couldn't reach the server. Try again.",
      ),
    ),
  );
  await tester.pumpAndSettle();
  return noticeRect(tester);
}

Rect noticeRect(WidgetTester tester) => tester.getRect(
  find
      .descendant(of: find.byType(SnackBar), matching: find.byType(Material))
      .first,
);

void main() {
  const wide = Size(1280, 820);
  for (final (size, desktop) in const [
    (Size(390, 844), false),
    (Size(320, 568), false),
    (wide, false),
    (wide, true),
  ]) {
    for (final scale in const [1.0, 3.12]) {
      final window =
          "${size.width.round()}x${size.height.round()}"
          "${desktop ? " on a desktop" : ""} at $scale";
      testWidgets(
        variant: TargetPlatformVariant.only(
          desktop ? TargetPlatform.linux : TargetPlatform.android,
        ),
        "a notice sits above the message box, $window",
        (tester) async {
          final t = await openChat(tester, size: size, scale: scale);
          final bar = await notice(tester, t);

          // The usual gap is to the credits line, on top of the message box.
          final credits = tester.getRect(find.byType(CreditStatus));
          expect(credits.top - bar.bottom, inInclusiveRange(10.0, 24.0));
          final box = tester.getRect(find.byType(Composer));
          expect(box.top, greaterThan(credits.top));
          expect(bar.top, greaterThan(0.0));
        },
      );
    }
  }

  testWidgets("a notice follows the message box as it grows", (tester) async {
    final t = await openChat(tester, size: const Size(390, 844));
    final before = await notice(tester, t);
    await tester.enterText(find.byType(EditableText), "one\ntwo\nthree\nfour");
    await tester.pumpAndSettle();
    final box = tester.getRect(find.byType(Composer));
    expect(noticeRect(tester).bottom, lessThan(before.bottom));
    expect(noticeRect(tester).bottom, lessThan(box.top));
  });

  testWidgets("a notice clears the message box over a keyboard", (
    tester,
  ) async {
    final t = await openChat(tester, size: const Size(390, 844), scale: 3.12);
    tester.view.padding = const FakeViewPadding(top: 47);
    tester.view.viewPadding = const FakeViewPadding(top: 47, bottom: 34);
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await tester.pumpAndSettle();
    final bar = await notice(tester, t);
    final box = tester.getRect(find.byType(Composer));
    expect(box.bottom, lessThanOrEqualTo(544.0));
    expect(bar.bottom, lessThan(box.top));
    expect(bar.top, greaterThan(0.0));
  });

  testWidgets("a notice stays on screen where the box leaves it no room", (
    tester,
  ) async {
    final t = await openChat(tester, size: const Size(320, 568), scale: 3.12);
    tester.view.viewInsets = const FakeViewPadding(bottom: 250);
    await tester.pumpAndSettle();
    final bar = await notice(tester, t);
    expect(tester.takeException(), isNull);
    expect(bar.top, greaterThanOrEqualTo(0.0));
  });

  testWidgets("a dialog's notice stays at its foot", (tester) async {
    final t = await openChat(tester, size: wide);
    unawaited(openCredits(tester.element(find.byType(Composer)), t.store));
    await tester.pumpAndSettle();
    final bar = await notice(tester, t);
    final page = tester.getRect(find.byType(CreditsPage));
    expect(page.bottom - bar.bottom, 10.0);
  });
}
