// Every screen of signing up, in and recovering, and Settings' email, on a
// small phone and a desktop window, at the default text size and twice it,
// light and dark: nothing overflows, and each control has a label.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        AwaitingCodeEmailChange,
        AwaitingCodeSessionView,
        CodeTask,
        EmailChange,
        ErrorKind,
        ErrorView,
        FileCache,
        RecoveryCodeSessionView,
        RefusedEmailChange,
        SessionStep,
        SessionTask,
        SessionUpdate,
        SessionView,
        SignedOutSessionView,
        WorkingSessionView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/route/settings.dart' show EmailSetting;
import 'package:lexe_bot/store.dart' show RemoteServer;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart';
import 'readable_text.dart' show expectReadableText;

const staging = RemoteServer("https://staging.lexe.bot", staging: true);
const longEmail = "someone.with.a.long.name+lexe@example-company.co.uk";
const badCode = ErrorView(
  kind: ErrorKind.badCode,
  message: "That code is wrong or has expired.",
);

/// A signed-out screen: a session, and the button that opens its form.
typedef Screen = (String name, SessionView session, List<String> taps);

final List<Screen> screens = [
  (
    "sign-up",
    const SignedOutSessionView(
      signUpUnfinished: false,
      error: ErrorView(
        kind: ErrorKind.email,
        message: "Another account already uses that email",
      ),
    ),
    ["Create an account"],
  ),
  (
    "sign-up without an email",
    const SignedOutSessionView(signUpUnfinished: false),
    ["Create an account", "Sign up without an email"],
  ),
  (
    "code at sign-up",
    const AwaitingCodeSessionView(
      task: CodeTask.signUp,
      email: longEmail,
      mailKept: true,
      flow: "flow",
      inviteMonths: 0,
      mailedAt: 0,
      passwordNeeded: false,
      error: badCode,
    ),
    [],
  ),
  (
    "code at sign-in",
    const AwaitingCodeSessionView(
      task: CodeTask.signIn,
      email: longEmail,
      mailKept: true,
      flow: "flow",
      inviteMonths: 0,
      mailedAt: 0,
      passwordNeeded: false,
    ),
    [],
  ),
  (
    "sign-in",
    const SignedOutSessionView(
      signUpUnfinished: false,
      error: ErrorView(
        kind: ErrorKind.badLogin,
        message: "Wrong email or password",
      ),
    ),
    ["Sign in"],
  ),
  (
    "recover",
    const SignedOutSessionView(signUpUnfinished: false),
    ["Recover with a recovery code"],
  ),
  (
    "recovery code with an email",
    const RecoveryCodeSessionView(
      account: "1234 567 894",
      code: "ABCD EFGH IJKL MNOP QRST UVWX YZ23 4567",
      email: longEmail,
    ),
    [],
  ),
  (
    "recovery code without",
    const RecoveryCodeSessionView(
      account: "1234 567 894",
      code: "ABCD EFGH IJKL MNOP QRST UVWX YZ23 4567",
    ),
    [],
  ),
];

/// Settings' email, in each of its looks.
final List<(String, String?, EmailChange?)> emails = [
  ("an email", longEmail, null),
  ("none", null, null),
  (
    "a code to confirm",
    longEmail,
    const AwaitingCodeEmailChange(
      email: longEmail,
      mailKept: true,
      error: badCode,
    ),
  ),
  (
    "a removal refused",
    longEmail,
    const RefusedEmailChange(
      error: ErrorView(kind: ErrorKind.network, message: "Couldn't reach it"),
    ),
  ),
];

void main() {
  for (final (size, sizeName) in [
    (const Size(320, 568), "phone"),
    (const Size(1280, 800), "desktop"),
  ]) {
    for (final scale in [1.0, 2.0]) {
      for (final mode in [ThemeMode.light, ThemeMode.dark]) {
        final setup = "$sizeName, text x$scale, ${mode.name}";

        void sized(WidgetTester tester) {
          tester.view.physicalSize = size * tester.view.devicePixelRatio;
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        }

        for (final (name, session, taps) in screens) {
          testWidgets("$name: $setup", (tester) async {
            sized(tester);
            final semantics = tester.ensureSemantics();
            final t = TestStore(server: staging);
            t.apply(SessionUpdate(session: session));
            await tester.pumpWidget(
              LexeBotApp(store: t.store, appearance: Appearance(mode)),
            );
            await tester.pump();
            final checkContrast =
                name == "sign-up" && sizeName == "desktop" && scale == 1;
            if (checkContrast) expectReadableText(tester);
            for (final tap in taps) {
              await tester.scrollUntilVisible(
                find.text(tap),
                200,
                scrollable: find.byType(Scrollable).first,
              );
              await tester.pump();
              await tester.tap(find.text(tap));
              await tester.pumpAndSettle();
            }
            if (session is AwaitingCodeSessionView) {
              // The code checked, which the screen stays up for.
              t.apply(
                const SessionUpdate(
                  session: WorkingSessionView(
                    task: SessionTask.signUp,
                    step: SessionStep.contacting,
                    steps: [SessionStep.contacting],
                  ),
                ),
              );
              await tester.pump();
            }
            if (checkContrast) expectReadableText(tester);
            expect(tester.takeException(), isNull);
            await expectLater(
              tester,
              meetsGuideline(labeledTapTargetGuideline),
            );
            semantics.dispose();
          });
        }

        for (final (name, email, change) in emails) {
          testWidgets("Settings' email, $name: $setup", (tester) async {
            sized(tester);
            final semantics = tester.ensureSemantics();
            final t = TestStore(server: staging);
            await tester.pumpWidget(
              MaterialApp(
                theme: LxTheme.light(),
                darkTheme: LxTheme.dark(),
                themeMode: mode,
                home: Scaffold(
                  body: ListView(
                    children: [
                      EmailSetting(
                        store: t.store,
                        account: AccountView(
                          number: readyAccount.number,
                          email: email,
                          emailChange: change,
                          emailRefused: false,
                          changingPassword: false,
                          noRecoveryCode: false,
                          fileCache: FileCache.mb100,
                          modelConsent: true,
                          sendsFeedback: true,
                          erases: false,
                          erasesEntries: false,
                          sync_: readyAccount.sync_,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
            await tester.pump();
            expect(tester.takeException(), isNull);
            await expectLater(
              tester,
              meetsGuideline(labeledTapTargetGuideline),
            );
            semantics.dispose();
          });
        }
      }
    }
  }
}
