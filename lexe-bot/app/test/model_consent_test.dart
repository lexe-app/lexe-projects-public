// The step before an account's first use on a device: its words and links,
// its two ways on, and the chats in its place once the device keeps the
// agreement.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ConsentToModelsIntent,
        ReadySessionView,
        SessionUpdate,
        SignOutIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/connections.dart' show privacyPolicy, terms;
import 'package:lexe_bot/route/home.dart' show HomeShell;
import 'package:lexe_bot/route/signed_out.dart' show ModelConsentPage;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fixtures.dart';
import 'sign_in_test.dart' show tall;

/// The ready account, with its agreement on this device given or not.
AccountView account({required bool consent}) => AccountView(
  number: readyAccount.number,
  emailRefused: false,
  changingPassword: false,
  noRecoveryCode: false,
  modelConsent: consent,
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
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  testWidgets("unset, the step shows in the chats' place, in its words", (
    tester,
  ) async {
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
    expect(
      find.text(
        "By continuing you agree to the Terms and the Privacy Policy.",
        findRichText: true,
      ),
      findsOne,
    );
  });

  testWidgets("its links open the terms and the privacy policy", (
    tester,
  ) async {
    await pumpReady(tester, consent: false);
    await tester.tapOnText(find.textRange.ofSubstring("Terms"));
    await tester.tapOnText(find.textRange.ofSubstring("Privacy Policy"));
    expect(launcher.opened, [terms, privacyPolicy]);
  });

  testWidgets("\"Agree and continue\" asks the core to keep it, and the "
      "chats show once it has", (tester) async {
    final t = await pumpReady(tester, consent: false);
    await tester.tap(find.widgetWithText(FilledButton, "Agree and continue"));
    await tester.pump();
    expect(t.dispatched.last, const ConsentToModelsIntent());

    t.apply(
      SessionUpdate(session: ReadySessionView(account: account(consent: true))),
    );
    await tester.pump();
    expect(find.byType(ModelConsentPage), findsNothing);
    expect(find.byType(HomeShell), findsOne);
  });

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
  });

  testWidgets("set, the chats show and the step doesn't", (tester) async {
    await pumpReady(tester, consent: true);
    expect(find.byType(HomeShell), findsOne);
    expect(find.byType(ModelConsentPage), findsNothing);
  });
}
