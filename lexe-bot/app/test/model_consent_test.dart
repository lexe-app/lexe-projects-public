// The step before an account's first use on a device, which no platform
// shows now, so an iOS session goes straight to the chats. Switched on for
// iOS: its words, its two ways on, and the chats in its place once the
// device keeps the agreement.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ConsentToModelsIntent,
        FileCache,
        ReadySessionView,
        SessionUpdate,
        SignOutIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/home.dart' show HomeShell;
import 'package:lexe_bot/route/signed_out.dart' show ModelConsentPage;
import 'package:lexe_bot/widget/components.dart' show modelConsentPlatform;

import 'fixtures.dart';
import 'sign_in_test.dart' show tall;

final ios = TargetPlatformVariant.only(TargetPlatform.iOS);
final android = TargetPlatformVariant.only(TargetPlatform.android);

/// The ready account, with its agreement on this device given or not.
AccountView account({required bool consent}) => AccountView(
  number: readyAccount.number,
  emailRefused: false,
  changingPassword: false,
  noRecoveryCode: false,
  fileCache: FileCache.mb100,
  modelConsent: consent,
  sendsFeedback: true,
  erases: false,
  erasesEntries: false,
  sync_: readyAccount.sync_,
);

/// The app, signed in, with the agreement `consent` given or not.
Future<TestStore> pumpReady(
  WidgetTester tester, {
  required bool consent,
}) async {
  tall(tester);
  final t = TestStore()..signIn();
  t.apply(
    SessionUpdate(
      session: ReadySessionView(account: account(consent: consent)),
    ),
  );
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

void main() {
  testWidgets("off, as now, an iOS session without the agreement goes "
      "straight to the chats", (tester) async {
    await pumpReady(tester, consent: false);
    expect(find.byType(HomeShell), findsOne);
    expect(find.byType(ModelConsentPage), findsNothing);
  }, variant: ios);

  group("switched on for iOS", () {
    setUp(() => modelConsentPlatform = TargetPlatform.iOS);
    tearDown(() => modelConsentPlatform = null);

    testWidgets("unset on iOS, the step shows in the chats' place, in its "
        "words", (tester) async {
      await pumpReady(tester, consent: false);
      expect(find.byType(ModelConsentPage), findsOne);
      expect(find.byType(HomeShell), findsNothing);
      for (final line in [
        "Before you start",
        "To answer you, your agent sends what you write, your files and what "
            "it reads to an AI model. The models run in hardware enclaves at "
            "Tinfoil. Neither Tinfoil nor Lexe can read what is sent.",
        "When your agent searches the web, the words of the search go on to "
            "the search provider Exa, without your identity.",
        "Nothing of yours is used for ads or to train a model.",
      ]) {
        expect(find.text(line), findsOne);
      }
      // The sign-up form says what creating an account agrees to.
      expect(find.textContaining("agree", findRichText: true), findsNothing);
    }, variant: ios);

    testWidgets("unset elsewhere, the chats show and the step doesn't", (
      tester,
    ) async {
      await pumpReady(tester, consent: false);
      expect(find.byType(HomeShell), findsOne);
      expect(find.byType(ModelConsentPage), findsNothing);
    }, variant: android);

    testWidgets("\"Agree and continue\" asks the core to keep it, and the "
        "chats show once it has", (tester) async {
      final t = await pumpReady(tester, consent: false);
      await tester.tap(find.widgetWithText(FilledButton, "Agree and continue"));
      await tester.pump();
      expect(t.dispatched.last, const ConsentToModelsIntent());

      t.apply(
        SessionUpdate(
          session: ReadySessionView(account: account(consent: true)),
        ),
      );
      await tester.pump();
      expect(find.byType(ModelConsentPage), findsNothing);
      expect(find.byType(HomeShell), findsOne);
    }, variant: ios);

    testWidgets("\"Sign out\" asks as Sign out does elsewhere, and signs out", (
      tester,
    ) async {
      final t = await pumpReady(tester, consent: false);
      await tester.tap(find.widgetWithText(TextButton, "Sign out"));
      await tester.pumpAndSettle();
      expect(find.text("Sign out of this device?"), findsOne);
      await tester.tap(find.widgetWithText(FilledButton, "Sign out"));
      await tester.pumpAndSettle();
      expect(t.dispatched.last, const SignOutIntent());
      expect(t.dispatched, isNot(contains(const ConsentToModelsIntent())));
    }, variant: ios);

    testWidgets("set on iOS, the chats show and the step doesn't", (
      tester,
    ) async {
      await pumpReady(tester, consent: true);
      expect(find.byType(HomeShell), findsOne);
      expect(find.byType(ModelConsentPage), findsNothing);
    }, variant: ios);
  });
}
