// Signing up with an email or without, the screen for a mailed code, signing
// in with an email or an account number, recovering, asking for a link that
// resets the account, joining the waiting list, and the new account's
// recovery code, from hand-made views and from the fake's.

import 'dart:async' show Completer;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AwaitingCodeSessionView,
        CancelCodeIntent,
        CodeTask,
        EnterCodeIntent,
        ErrorKind,
        ErrorView,
        LockedSessionView,
        RecoverIntent,
        RecoveryCodeSessionView,
        ResendCodeIntent,
        SessionStep,
        SessionTask,
        SessionUpdate,
        SessionView,
        SignInIntent,
        SignUpIntent,
        SignedOutSessionView,
        SignupPolicy,
        WorkingSessionView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/connections.dart' show privacyPolicy, terms;
import 'package:lexe_bot/route/signed_out.dart'
    show RecoveryCodePage, WorkingPage;
import 'package:lexe_bot/store.dart'
    show ClientStore, FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show AccountNumber, Spinner;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'account_number_test.dart' show recordCopies;
import 'fake.dart';
import 'fixtures.dart';
import 'phone_width_test.dart' show paragraph, phone;

const strong = "a long and unusual passphrase";
const signedOut = SignedOutSessionView(signUpUnfinished: false);
const codeSignUp = AwaitingCodeSessionView(
  task: CodeTask.signUp,
  email: "new@example.com",
  mailKept: true,
  flow: "flow",
  inviteMonths: 0,
  mailedAt: 0,
  passwordNeeded: false,
);
const codeSignIn = AwaitingCodeSessionView(
  task: CodeTask.signIn,
  email: "user@example.com",
  mailKept: true,
  flow: "flow",
  inviteMonths: 0,
  mailedAt: 0,
  passwordNeeded: false,
);

/// The line that names where `codeSignUp`'s code went.
const signUpSentTo =
    "Enter the code we sent to new@example.com. The code works for 10 minutes.";
const keptNote = "Mail to this address is kept here, not sent.";
const dev = RemoteServer("http://127.0.0.1:3300");
const staging = RemoteServer("https://staging.lexe.bot", staging: true);

Future<TestStore> pumpSession(
  WidgetTester tester,
  SessionView session, {
  Server server = const FakeServer(),
  SignupPolicy? policy,
}) async {
  tall(tester);
  final t = TestStore(server: server)..answerPolicy = () async => policy;
  t.apply(SessionUpdate(session: session));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  // Past the zone the app tells the client at start.
  t.dispatched.clear();
  return t;
}

/// A window tall enough for each form and its buttons, which sit below it.
void tall(WidgetTester tester) {
  tester.view.physicalSize =
      const Size(800, 1400) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

Future<void> show(TestStore t, WidgetTester tester, SessionView session) async {
  t.apply(SessionUpdate(session: session));
  await frames(tester);
}

/// Pumps a few frames, as spinners never settle.
Future<void> frames(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Finder field(String label) => find.widgetWithText(TextField, label);

/// What the field labelled `label` holds.
String textOf(WidgetTester tester, String label) =>
    tester.widget<TextField>(field(label)).controller!.text;

/// The error the field labelled `label` shows, if any.
String? errorOf(WidgetTester tester, String label) =>
    tester.widget<TextField>(field(label)).decoration!.errorText;

/// Types a strong password and its confirmation, and waits for the verdict.
Future<void> typePasswords(
  WidgetTester tester, {
  String? confirm,
  bool recovering = false,
}) async {
  final label = recovering ? "New password" : "Password";
  await tester.enterText(field(label), strong);
  await tester.enterText(field("Confirm password"), confirm ?? strong);
  await verdict(tester, recovering ? "Recover account" : "Continue");
}

/// The button labelled `label`, once it is enabled and can be tapped.
Finder enabledButton(String label) => find
    .ancestor(
      of: find.text(label),
      matching: find.byWidgetPredicate(
        (widget) => widget is ButtonStyleButton && widget.onPressed != null,
      ),
    )
    .hitTestable();

/// Waits for the core to call the password strong and for `label` to be
/// enabled. The core checks the password again when the email changes.
Future<void> verdict(WidgetTester tester, String label) async {
  // Advance the typing debounce on the test clock. The core runs outside it.
  await tester.pump(const Duration(milliseconds: 250));
  final button = enabledButton(label);
  await drawUntil(
    tester,
    () =>
        find.text("Strong password").evaluate().isNotEmpty &&
        button.evaluate().isNotEmpty,
    what: "a strong password and an enabled $label button",
    within: const Duration(seconds: 30),
  );
}

/// Taps `label` once it can be tapped, and waits for the form it opens.
Future<void> openForm(WidgetTester tester, String label) async {
  final button = enabledButton(label);
  await untilShown(tester, button);
  await tester.tap(button);
  await tester.pumpAndSettle();
}

/// Opens the form that asks for a reset link, by the recover form.
Future<void> openReset(WidgetTester tester) async {
  await openForm(tester, "Recover with a recovery code");
  await openForm(
    tester,
    "Lost the recovery code too? Reset the account by email",
  );
}

void main() {
  group("sign-up", () {
    Future<TestStore> openSignUp(
      WidgetTester tester, {
      Server server = const FakeServer(),
    }) async {
      final t = await pumpSession(tester, signedOut, server: server);
      await tester.tap(find.text("Create an account"));
      await tester.pumpAndSettle();
      return t;
    }

    testWidgets("asks for an email first, and goes without one, keeping "
        "what was typed", (tester) async {
      await openSignUp(tester);
      expect(find.text("Create your account"), findsOneWidget);
      expect(
        find.text(
          "Your password encrypts everything, so choose a strong password. "
          "Nobody at lexe.bot can read your password or recover what the "
          "password encrypts.",
        ),
        findsOneWidget,
      );
      expect(
        find.text(
          "You sign in with this address, and get your receipts there.",
        ),
        findsOneWidget,
      );
      // What a reset by email keeps waits behind its question.
      const reset =
          "Your recovery code, which you get next, lets you set a new "
          "password. If you lose the password and the code, a link mailed to "
          "this address can reset your account. You then keep the account "
          "number, plan and credits, but lose the chats and files. Anyone who "
          "can read that mailbox can reset your account too.";
      expect(find.text(reset), findsNothing);
      final question = find.text("What if I lose my password?");
      await tester.tap(question);
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text(reset)).dx,
        tester.getTopLeft(question).dx,
      );
      expect(field("Confirm password"), findsOneWidget);
      expect(find.text("Continue"), findsOneWidget);
      await tester.enterText(field("Email"), "new@example.com");
      await tester.enterText(field("Password"), "typed");

      await tester.tap(find.text("Sign up without an email"));
      await tester.pumpAndSettle();
      expect(field("Email"), findsNothing);
      expect(
        find.text(
          "You don't need an email or phone number. You'll sign in with an "
          "account number we give you, and your password, which encrypts "
          "everything.",
        ),
        findsOneWidget,
      );
      expect(find.text("Create account"), findsOneWidget);
      expect(textOf(tester, "Password"), "typed");

      await tester.tap(find.text("Sign up with an email"));
      await tester.pumpAndSettle();
      expect(textOf(tester, "Email"), "new@example.com");
      expect(textOf(tester, "Password"), "typed");
    });

    testWidgets("says under its button, with an email or without, that "
        "creating an account agrees to the terms and the privacy policy, "
        "each a link", (tester) async {
      final launcher = RecordingLauncher();
      UrlLauncherPlatform.instance = launcher;
      await openSignUp(tester);
      const line =
          "By creating an account you agree to the Terms and the Privacy "
          "Policy.";
      for (final (button, other) in [
        ("Continue", "Sign up without an email"),
        ("Create account", "Sign up with an email"),
      ]) {
        // Between the main button and the other way to sign up.
        final at = tester.getRect(find.text(line, findRichText: true));
        final main = find.widgetWithText(FilledButton, button);
        expect(at.top, greaterThan(tester.getRect(main).bottom));
        expect(at.bottom, lessThan(tester.getRect(find.text(other)).top));
        await tester.tap(find.text(other));
        await tester.pumpAndSettle();
      }

      await tester.tapOnText(find.textRange.ofSubstring("Terms"));
      await tester.tapOnText(find.textRange.ofSubstring("Privacy Policy"));
      expect(launcher.opened, [terms, privacyPolicy]);
    });

    testWidgets("sends the email trimmed, or none", (tester) async {
      final t = await openSignUp(tester);
      final email = tester.widget<TextField>(field("Email"));
      expect(email.autofillHints, contains(AutofillHints.username));
      await tester.enterText(field("Email"), " new@example.com ");
      await typePasswords(tester);
      await tester.tap(find.text("Continue"));
      await tester.pump();
      expect(
        t.dispatched.last,
        const SignUpIntent(password: strong, email: "new@example.com"),
      );
      // As a password manager saves it.
      expect(textOf(tester, "Email"), "new@example.com");

      await tester.tap(find.text("Sign up without an email"));
      await tester.pumpAndSettle();
      // Trimming the email had the core judge the password again.
      await verdict(tester, "Create account");
      await tester.tap(find.text("Create account"));
      expect(t.dispatched.last, const SignUpIntent(password: strong));
    });

    testWidgets("sends nothing until the passwords match", (tester) async {
      final t = await openSignUp(tester);
      await tester.enterText(field("Email"), "new@example.com");
      await typePasswords(tester, confirm: "a long and unusual passphras");
      expect(find.text("The passwords don't match."), findsNothing);
      await tester.tap(find.text("Continue"));
      await tester.pump();
      expect(t.dispatched, isEmpty);
      expect(errorOf(tester, "Confirm password"), "The passwords don't match.");
    });

    testWidgets("shows an email's refusal by its field, the form as it was", (
      tester,
    ) async {
      final t = await openSignUp(tester);
      await tester.enterText(field("Email"), "taken@example.com");
      await typePasswords(tester);
      await tester.tap(find.text("Continue"));
      await show(
        t,
        tester,
        const AwaitingCodeSessionView(
          task: CodeTask.signUp,
          email: "taken@example.com",
          mailKept: true,
          flow: "flow",
          inviteMonths: 0,
          mailedAt: 0,
          passwordNeeded: false,
        ),
      );
      expect(find.text("Check your email"), findsOneWidget);

      await show(
        t,
        tester,
        const SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(
            kind: ErrorKind.email,
            message: "Another account already uses that email",
          ),
        ),
      );
      expect(find.text("Create your account"), findsOneWidget);
      expect(textOf(tester, "Email"), "taken@example.com");
      expect(textOf(tester, "Password"), strong);
      expect(
        errorOf(tester, "Email"),
        "Another account already uses that email",
      );
    });

    testWidgets("shows an invite's refusal, keeping the email", (tester) async {
      final t = await openSignUp(tester);
      expect(field("Invite code"), findsNothing);
      await tester.enterText(field("Email"), "new@example.com");
      await show(
        t,
        tester,
        const SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(
            kind: ErrorKind.invite,
            message: "Sign-up needs a valid invite code",
          ),
        ),
      );
      expect(textOf(tester, "Email"), "new@example.com");
      final invite = tester.widget<TextField>(field("Invite code"));
      expect(invite.decoration!.errorText, "Sign-up needs a valid invite code");
      expect(invite.decoration!.helperText, "lexe.bot is invite-only for now.");
    });

    testWidgets("keeps an invite's field and focus as the error moves to the "
        "email", (tester) async {
      final t = await openSignUp(tester, server: staging);
      await tester.enterText(field("Email"), "new@example.com");
      await typePasswords(tester);
      await show(
        t,
        tester,
        const SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(
            kind: ErrorKind.invite,
            message: "Sign-up needs a valid invite code",
          ),
        ),
      );

      await tester.enterText(field("Email"), "new@example");
      final invite = field("Invite code");
      await tester.enterText(invite, "LEXE");
      await verdict(tester, "Continue");
      await tester.tap(find.text("Continue"));
      expect(t.dispatched.last, isA<SignUpIntent>());
      final before = tester.element(invite);

      // The client refuses a malformed email before its first step, so the
      // form stays up.
      const malformed = "That isn't an email address";
      await show(
        t,
        tester,
        const SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(kind: ErrorKind.email, message: malformed),
        ),
      );
      expect(errorOf(tester, "Email"), malformed);
      expect(errorOf(tester, "Invite code"), isNull);
      expect(tester.element(invite), same(before));
      final text = find.descendant(
        of: invite,
        matching: find.byType(EditableText),
      );
      expect(tester.widget<EditableText>(text).focusNode.hasFocus, isTrue);
    });

    testWidgets("goes on asking for an invite until the form is left", (
      tester,
    ) async {
      final t = await openSignUp(tester);
      for (final error in const [
        ErrorView(kind: ErrorKind.invite, message: "Sign-up needs an invite"),
        ErrorView(kind: ErrorKind.email, message: "That isn't an email"),
      ]) {
        await show(
          t,
          tester,
          SignedOutSessionView(signUpUnfinished: false, error: error),
        );
        expect(field("Invite code"), findsOneWidget);
      }
      await tester.tap(find.text("Sign up without an email"));
      await tester.pumpAndSettle();
      expect(field("Invite code"), findsOneWidget);

      await tester.tap(find.byTooltip("Back"));
      await tester.pumpAndSettle();
      await openForm(tester, "Create an account");
      expect(field("Invite code"), findsNothing);
    });

    const stagingHint =
        "Staging only: the invite code keeps people outside Lexe from making "
        "free accounts. Get your code at staging.lexe.bot.";

    testWidgets("asks staging's invite, and says why", (tester) async {
      await openSignUp(tester, server: staging);
      expect(field("Invite code"), findsOneWidget);
      expect(find.text(stagingHint), findsOneWidget);
      await tester.tap(find.text("Sign up without an email"));
      await tester.pumpAndSettle();
      expect(find.text(stagingHint), findsOneWidget);
    });

    testWidgets("no other server says staging's why", (tester) async {
      for (final server in const <Server>[FakeServer(), dev]) {
        await openSignUp(tester, server: server);
        expect(field("Invite code"), findsNothing);
        expect(find.text(stagingHint), findsNothing);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    });
  });

  group("the code screen", () {
    testWidgets("at sign-up: the code as typed, a new one, another email", (
      tester,
    ) async {
      final t = await pumpSession(tester, codeSignUp);
      expect(find.text("Check your email"), findsOneWidget);
      expect(find.text(signUpSentTo), findsOne);
      expect(find.text("Spaces, dashes and case don't matter."), findsOne);
      expect(
        find.text("Signing in with your account number takes no code."),
        findsNothing,
      );
      expect(find.textContaining("This invite"), findsNothing);
      final code = tester.widget<TextField>(field("Code"));
      expect(code.autofillHints, [AutofillHints.oneTimeCode]);
      expect(code.autocorrect, isFalse);
      expect(code.enableSuggestions, isFalse);
      expect(code.inputFormatters, isNull);

      // Nothing to send until something is typed.
      final button = find.widgetWithText(FilledButton, "Create account");
      expect(tester.widget<FilledButton>(button).onPressed, isNull);
      await tester.enterText(field("Code"), " 1234 abCD ");
      await tester.pump();
      await tester.tap(button);
      expect(t.dispatched.last, const EnterCodeIntent(code: " 1234 abCD "));

      await tester.tap(find.text("Send a new code"));
      await tester.pump();
      expect(t.dispatched.last, const ResendCodeIntent());
      expect(textOf(tester, "Code"), isEmpty);
      expect(find.text("A new code is on its way."), findsOneWidget);
      // Until a code is entered.
      await tester.enterText(field("Code"), "1234-5678");
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, "Create account"));
      await tester.pump();
      expect(find.text("A new code is on its way."), findsNothing);

      await tester.tap(find.text("Use another email"));
      expect(t.dispatched.last, const CancelCodeIntent());
    });

    testWidgets("at sign-in", (tester) async {
      final t = await pumpSession(tester, codeSignIn);
      expect(
        find.text(
          "Enter the sign-in code we sent to user@example.com. The code works "
          "for 10 minutes.",
        ),
        findsOneWidget,
      );
      expect(
        find.text("Signing in with your account number takes no code."),
        findsOneWidget,
      );
      expect(find.widgetWithText(FilledButton, "Sign in"), findsOneWidget);
      await tester.tap(find.text("Back"));
      expect(t.dispatched.last, const CancelCodeIntent());

      // Back at the form to sign in, with the address.
      await show(t, tester, signedOut);
      expect(textOf(tester, "Email or account number"), "user@example.com");
    });

    testWidgets("stays up while the code is checked, then shows it wrong", (
      tester,
    ) async {
      final t = await pumpSession(tester, codeSignIn);
      await tester.enterText(field("Code"), "1111-2222");
      await show(
        t,
        tester,
        const WorkingSessionView(
          task: SessionTask.signIn,
          step: SessionStep.contacting,
          steps: [SessionStep.contacting],
        ),
      );
      expect(find.text("Check your email"), findsOneWidget);
      expect(find.text("Contacting lexe.bot"), findsOneWidget);
      expect(tester.widget<TextField>(field("Code")).enabled, isFalse);
      final signIn = find.widgetWithText(FilledButton, "Sign in");
      expect(tester.widget<FilledButton>(signIn).onPressed, isNull);

      await show(
        t,
        tester,
        const AwaitingCodeSessionView(
          task: CodeTask.signIn,
          email: "user@example.com",
          mailKept: true,
          flow: "flow",
          inviteMonths: 0,
          mailedAt: 0,
          passwordNeeded: false,
          error: ErrorView(
            kind: ErrorKind.badCode,
            message: "That code is wrong or has expired.",
          ),
        ),
      );
      expect(errorOf(tester, "Code"), "That code is wrong or has expired.");
      expect(textOf(tester, "Code"), "1111-2222");
      expect(tester.widget<TextField>(field("Code")).enabled, isTrue);
    });

    testWidgets("announces a wrong code where the platform announces", (
      tester,
    ) async {
      final announced = <String>[];
      tester.binding.defaultBinaryMessenger
          .setMockDecodedMessageHandler<Object?>(SystemChannels.accessibility, (
            message,
          ) async {
            final event = message! as Map<Object?, Object?>;
            if (event["type"] == "announce") {
              announced.add(
                (event["data"]! as Map<Object?, Object?>)["message"]! as String,
              );
            }
            return null;
          });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger
            .setMockDecodedMessageHandler(SystemChannels.accessibility, null),
      );
      tester.platformDispatcher.accessibilityFeaturesTestValue =
          const FakeAccessibilityFeatures(supportsAnnounce: true);
      addTearDown(
        tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
      );

      final t = await pumpSession(tester, codeSignIn);
      expect(announced, isEmpty);
      await show(
        t,
        tester,
        const AwaitingCodeSessionView(
          task: CodeTask.signIn,
          email: "user@example.com",
          mailKept: true,
          flow: "flow",
          inviteMonths: 0,
          mailedAt: 0,
          passwordNeeded: false,
          error: ErrorView(
            kind: ErrorKind.badCode,
            message: "That code is wrong or has expired.",
          ),
        ),
      );
      expect(announced, ["That code is wrong or has expired."]);
    });

    for (final (months, line) in [
      (1, "This invite includes your first month free."),
      (3, "This invite includes your first 3 months free."),
    ]) {
      testWidgets("says an invite comps $months months", (tester) async {
        await pumpSession(
          tester,
          AwaitingCodeSessionView(
            task: CodeTask.signUp,
            email: "new@example.com",
            mailKept: true,
            flow: "flow",
            inviteMonths: months,
            mailedAt: 0,
            passwordNeeded: false,
          ),
        );
        expect(find.text(line), findsOne);
      });
    }

    testWidgets("tells the fake's code", (tester) async {
      await pumpSession(tester, codeSignUp);
      expect(find.text("Demo: the code is 1234-5678."), findsOneWidget);
      expect(find.text(keptNote), findsNothing);
    });

    testWidgets("gives a server's page of mail, and copies it", (tester) async {
      final copied = recordCopies(tester);
      await pumpSession(
        tester,
        const AwaitingCodeSessionView(
          task: CodeTask.signUp,
          email: "a+b@c.co",
          mailKept: true,
          flow: "flow",
          inviteMonths: 0,
          mailedAt: 0,
          passwordNeeded: false,
        ),
        server: dev,
      );
      const page = "http://127.0.0.1:3300/fake/mail?to=a%2Bb%40c.co";
      expect(find.text(keptNote), findsOneWidget);
      expect(find.text(page), findsOneWidget);
      expect(find.text("Demo: the code is 1234-5678."), findsNothing);
      await tester.tap(find.byTooltip("Copy"));
      await tester.pump();
      expect(copied, [page]);
      expect(Uri.parse(page).queryParameters["to"], "a+b@c.co");
    });

    testWidgets("names no page for mail the server sent", (tester) async {
      await pumpSession(
        tester,
        const AwaitingCodeSessionView(
          task: CodeTask.signIn,
          email: "user@example.com",
          mailKept: false,
          flow: "flow",
          inviteMonths: 0,
          mailedAt: 0,
          passwordNeeded: false,
        ),
        server: dev,
      );
      const sentTo =
          "Enter the sign-in code we sent to user@example.com. The code works "
          "for 10 minutes.";
      expect(find.text(sentTo), findsOneWidget);
      expect(find.text(keptNote), findsNothing);
    });
  });

  group("signing in", () {
    testWidgets("says nothing of the terms", (tester) async {
      await pumpSession(tester, signedOut);
      await tester.tap(find.widgetWithText(OutlinedButton, "Sign in"));
      await tester.pumpAndSettle();
      expect(field("Email or account number"), findsOne);
      expect(find.textContaining("agree", findRichText: true), findsNothing);
    });

    testWidgets("says plainly, over the form, that the account was reset", (
      tester,
    ) async {
      const notice =
          "This account was reset on Nov 20. Sign in with the account's new "
          "password.";
      await pumpSession(
        tester,
        const SignedOutSessionView(
          error: ErrorView(kind: ErrorKind.accountReset, message: notice),
          signUpUnfinished: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(field("Email or account number"), findsOneWidget);

      // A notice, not an error.
      final shown = find.text(notice);
      expect(shown, findsOneWidget);
      final p = LxPalette.of(tester.element(shown));
      expect(tester.widget<Text>(shown).style?.color, p.foreground);
      expect(find.byIcon(LxIcons.error), findsNothing);
      expect(find.text("Couldn't sign in"), findsNothing);

      // Moving on from it, it is gone.
      await tester.tap(find.byTooltip("Back"));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(OutlinedButton, "Sign in"));
      await tester.pumpAndSettle();
      expect(find.text(notice), findsNothing);
    });

    testWidgets("says plainly, over the form, that the password changed", (
      tester,
    ) async {
      const notice =
          "Your password was changed. Sign in with the new password.";
      await pumpSession(
        tester,
        const SignedOutSessionView(
          error: ErrorView(kind: ErrorKind.passwordChanged, message: notice),
          signUpUnfinished: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(field("Email or account number"), findsOneWidget);
      expect(find.text(notice), findsOneWidget);
      expect(find.byIcon(LxIcons.error), findsNothing);
      expect(find.text("Couldn't sign in"), findsNothing);
    });

    testWidgets("takes an email or an account number in one field", (
      tester,
    ) async {
      final t = await pumpSession(tester, signedOut);
      await tester.tap(find.widgetWithText(OutlinedButton, "Sign in"));
      await tester.pumpAndSettle();
      final name = tester.widget<TextField>(field("Email or account number"));
      expect(name.autofillHints, [AutofillHints.username]);

      // A number pasted grouped is kept bare, as autofill takes it, and
      // drawn grouped.
      await tester.enterText(field("Email or account number"), "1234 567 894");
      await tester.enterText(field("Password"), "password");
      await tester.pump();
      expect(textOf(tester, "Email or account number"), "1234567894");
      await tester.tap(find.widgetWithText(FilledButton, "Sign in"));
      expect(
        t.dispatched.last,
        const SignInIntent(name: "1234567894", password: "password"),
      );

      await tester.enterText(
        field("Email or account number"),
        " user@example.com ",
      );
      await tester.tap(find.widgetWithText(FilledButton, "Sign in"));
      await tester.pump();
      expect(
        t.dispatched.last,
        const SignInIntent(name: "user@example.com", password: "password"),
      );
      expect(textOf(tester, "Email or account number"), "user@example.com");

      const typo = "That isn't a lexe.bot account number: check it for a typo";
      await show(
        t,
        tester,
        const SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(kind: ErrorKind.accountNumber, message: typo),
        ),
      );
      expect(errorOf(tester, "Email or account number"), typo);
    });
  });

  testWidgets("recovering asks for the new password twice", (tester) async {
    final t = await pumpSession(tester, signedOut);
    await tester.tap(find.text("Recover with a recovery code"));
    await tester.pumpAndSettle();
    expect(field("Recovery code"), findsOneWidget);
    await tester.enterText(field("Recovery code"), "ABCD EFGH");
    await typePasswords(tester, recovering: true, confirm: "other");
    await tester.tap(find.text("Recover account"));
    await tester.pump();
    expect(t.dispatched, isEmpty);
    expect(errorOf(tester, "Confirm password"), "The passwords don't match.");

    await typePasswords(tester, recovering: true);
    await tester.tap(find.text("Recover account"));
    expect(
      t.dispatched.last,
      const RecoverIntent(code: "ABCD EFGH", password: strong),
    );
  });

  testWidgets("the steps under way can all be read in the largest text", (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 568);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 3.12;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: const WorkingPage(
          working: WorkingSessionView(
            task: SessionTask.signIn,
            step: SessionStep.stretching,
            steps: [
              SessionStep.contacting,
              SessionStep.stretching,
              SessionStep.syncing,
            ],
          ),
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    final last = find.text("Loading your chats");
    await tester.ensureVisible(last);
    await frames(tester);
    expect(tester.getRect(last).bottom, lessThanOrEqualTo(568));
  });

  // The client's steps take the form's place, so it opens again on a refusal.
  for (final (open, kind, reason) in const [
    (
      "Create an account",
      ErrorKind.invite,
      "Sign-up needs a valid invite code",
    ),
    (
      "Create an account",
      ErrorKind.password,
      "This password is too easy to guess",
    ),
    ("Create an account", ErrorKind.other, "Couldn't create the account"),
    (
      "Recover with a recovery code",
      ErrorKind.other,
      "Couldn't recover the account",
    ),
    ("Sign in", ErrorKind.other, "Couldn't sign in"),
    ("Create an account", ErrorKind.email, "That isn't an email address"),
    ("Sign in", ErrorKind.accountNumber, "That isn't an account number"),
    (
      "Recover with a recovery code",
      ErrorKind.recoveryCode,
      "That isn't a recovery code",
    ),
    (
      "Sign in",
      ErrorKind.passwordChanged,
      "Your password was changed. Sign in with the new password.",
    ),
  ]) {
    for (final scale in [1.0, 3.12]) {
      testWidgets('shows "$reason" on a small phone, text scale $scale', (
        tester,
      ) async {
        final t = await pumpSession(tester, signedOut);
        await openForm(tester, open);

        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(320, 568);
        tester.view.padding = const FakeViewPadding(top: 20);
        addTearDown(tester.view.reset);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await show(
          t,
          tester,
          const WorkingSessionView(
            task: SessionTask.signUp,
            step: SessionStep.contacting,
            steps: [SessionStep.contacting],
          ),
        );
        await show(
          t,
          tester,
          SignedOutSessionView(
            signUpUnfinished: false,
            error: ErrorView(kind: kind, message: reason),
          ),
        );
        final keyboard = tester.testTextInput.isVisible ? 260.0 : 0.0;
        tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
        await frames(tester);

        final shown = tester.getRect(find.text(reason).last);
        final top = tester.getRect(find.byType(AppBar)).bottom;
        final bottom = 568 - keyboard;
        expect(shown.top, greaterThanOrEqualTo(top));
        // The notice in the largest text is taller than the screen.
        if (shown.height <= bottom - top) {
          expect(shown.bottom, lessThan(bottom));
        }
        expect(tester.takeException(), isNull);
      });
    }
  }

  for (final (reason, scale) in const [
    ("That isn't a recovery code", 3.12),
    (
      "This is an old recovery code. Sign in with your password and make a new "
          "recovery code in Settings, or reset by email.",
      1.0,
    ),
  ]) {
    testWidgets('shows all of "$reason" on a small phone, text scale $scale', (
      tester,
    ) async {
      await phone(tester);
      final t = await pumpSession(tester, signedOut);
      await openForm(tester, "Recover with a recovery code");
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 568);
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await show(
        t,
        tester,
        SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(kind: ErrorKind.recoveryCode, message: reason),
        ),
      );
      expect(paragraph(tester, reason).didExceedMaxLines, isFalse);
    });
  }

  // The client refuses what it can check itself before its first step, so the
  // form stays as it was, scrolled down and with the keyboard up.
  for (final (open, typed, kind, reason) in const [
    (
      "Create an account",
      "Confirm password",
      ErrorKind.email,
      "That isn't an email address",
    ),
    (
      "Create an account",
      "Confirm password",
      ErrorKind.password,
      "Password must not start or end with a space",
    ),
    (
      "Sign in",
      "Password",
      ErrorKind.accountNumber,
      "That isn't an account number",
    ),
    (
      "Recover with a recovery code",
      "Confirm password",
      ErrorKind.recoveryCode,
      "That isn't a recovery code",
    ),
  ]) {
    for (final scale in [1.0, 3.12]) {
      testWidgets('scrolls to "$reason" above a small phone\'s keyboard, '
          "text scale $scale", (tester) async {
        // Loads the app's font before anything is laid out in it.
        await phone(tester);
        final t = await pumpSession(tester, signedOut);
        await openForm(tester, open);
        await tester.showKeyboard(field(typed));

        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(320, 568);
        tester.view.viewInsets = const FakeViewPadding(bottom: 260);
        addTearDown(tester.view.reset);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await frames(tester);
        final page = tester.state<ScrollableState>(
          find.byType(Scrollable).first,
        );
        page.position.jumpTo(page.position.maxScrollExtent);
        await frames(tester);

        await show(
          t,
          tester,
          SignedOutSessionView(
            signUpUnfinished: false,
            error: ErrorView(kind: kind, message: reason),
          ),
        );
        final shown = tester.getRect(
          find.text(reason, skipOffstage: false).last,
        );
        expect(
          shown.top,
          greaterThan(tester.getRect(find.byType(AppBar)).bottom),
        );
        expect(shown.bottom, lessThanOrEqualTo(568 - 260));
        expect(tester.takeException(), isNull);
      });
    }
  }

  for (final scale in [1.0, 3.12]) {
    testWidgets("shows why an unlock failed above a small phone's keyboard, "
        "text scale $scale", (tester) async {
      // Loads the app's font before anything is laid out in it.
      await phone(tester);
      const locked = LockedSessionView(account: "1234 567 894");
      final t = await pumpSession(tester, locked);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 568);
      tester.view.padding = const FakeViewPadding(top: 24);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      tester.view.viewInsets = const FakeViewPadding(bottom: 260);
      const reason = "Wrong password";
      await show(
        t,
        tester,
        const WorkingSessionView(
          task: SessionTask.unlock,
          step: SessionStep.unlocking,
          steps: [SessionStep.unlocking],
        ),
      );
      await show(
        t,
        tester,
        const LockedSessionView(
          account: "1234 567 894",
          error: ErrorView(kind: ErrorKind.badLogin, message: reason),
        ),
      );

      expect(tester.testTextInput.isVisible, isTrue);
      final shown = tester.getRect(find.text(reason));
      expect(
        shown.top,
        greaterThan(tester.getRect(find.byType(AppBar)).bottom),
      );
      expect(shown.bottom, lessThanOrEqualTo(568 - 260));
      expect(tester.takeException(), isNull);
    });
  }

  group("resetting by email", () {
    const mailed =
        "If an account has this address, we've mailed a link to the "
        "address.";
    const browser =
        "Open the link in a browser to reset the account, then sign in here "
        "with the new password.";
    final send = find.byType(FilledButton);

    testWidgets("asks for the address, trimmed, and says what comes next", (
      tester,
    ) async {
      final t = await pumpSession(tester, signedOut);
      await openReset(tester);
      expect(find.text("Reset the account by email"), findsOneWidget);
      expect(tester.widget<FilledButton>(send).onPressed, isNull);

      await tester.enterText(field("Email"), " user@example.com ");
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, "Send the link"));
      await tester.pumpAndSettle();
      expect(t.askedReset, ["user@example.com"]);
      // As a password manager saves it.
      expect(textOf(tester, "Email"), "user@example.com");
      expect(find.text(mailed), findsOneWidget);
      expect(find.text(browser), findsOneWidget);

      // The answer is about the address it was given.
      await tester.enterText(field("Email"), "other@example.com");
      await tester.pump();
      expect(find.text(mailed), findsNothing);
      expect(find.widgetWithText(TextButton, "Sign in"), findsNothing);

      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(t.askedReset, ["user@example.com", "other@example.com"]);
      await tester.tap(find.widgetWithText(TextButton, "Sign in"));
      await tester.pumpAndSettle();
      expect(field("Email or account number"), findsOneWidget);
    });

    testWidgets("holds the form until lexe.bot answers", (tester) async {
      final t = await pumpSession(tester, signedOut);
      final answer = Completer<ErrorView?>();
      t.answerReset = (_) => answer.future;
      await openReset(tester);
      await tester.enterText(field("Email"), "user@example.com");
      await tester.pump();
      await tester.tap(send);
      await tester.pump();
      expect(find.byType(Spinner), findsOneWidget);
      expect(tester.widget<TextField>(field("Email")).enabled, isFalse);
      expect(tester.widget<FilledButton>(send).onPressed, isNull);

      answer.complete(null);
      await tester.pumpAndSettle();
      expect(find.byType(Spinner), findsNothing);
      expect(find.text(mailed), findsOneWidget);
      expect(t.askedReset, ["user@example.com"]);
    });

    testWidgets("shows a refusal as the other forms do: an address's by its "
        "field, else under the form", (tester) async {
      final t = await pumpSession(tester, signedOut);
      await openReset(tester);
      await tester.enterText(field("Email"), "user@example.com");
      await tester.pump();
      for (final refusal in const [
        ErrorView(kind: ErrorKind.rateLimited, message: "Too many attempts"),
        ErrorView(kind: ErrorKind.network, message: "Can't reach lexe.bot"),
      ]) {
        t.answerReset = (_) async => refusal;
        await tester.tap(send);
        await tester.pumpAndSettle();
        expect(find.text("Couldn't send the link"), findsOneWidget);
        expect(find.text(refusal.message), findsOneWidget);
        expect(find.text(mailed), findsNothing);
        expect(errorOf(tester, "Email"), isNull);
      }

      const malformed = "That isn't an email address";
      t.answerReset = (_) async =>
          const ErrorView(kind: ErrorKind.email, message: malformed);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(errorOf(tester, "Email"), malformed);
      expect(find.text("Couldn't send the link"), findsNothing);
    });
  });

  group("the waiting list", () {
    const inviteOnly = "lexe.bot is invite-only for now.";
    const mailed = "Check your mail to confirm your place.";
    const browser =
        "The link in the mail works for an hour, and opens in a "
        "browser.";
    final join = find.widgetWithText(FilledButton, "Join");

    /// The join page, from a landing where signing up needs an invite.
    Future<TestStore> openJoin(WidgetTester tester) async {
      final t = await pumpSession(
        tester,
        signedOut,
        policy: SignupPolicy.inviteOnly,
      );
      await tester.tap(find.text("Join the waiting list"));
      await tester.pumpAndSettle();
      return t;
    }

    testWidgets("is offered beside an invite where one is needed", (
      tester,
    ) async {
      await pumpSession(tester, signedOut, policy: SignupPolicy.inviteOnly);
      expect(find.text(inviteOnly), findsOneWidget);
      expect(find.text("Create an account"), findsNothing);
      await tester.tap(find.text("I have an invite code"));
      await tester.pumpAndSettle();
      expect(find.text("Create your account"), findsOneWidget);
      final invite = tester.widget<TextField>(field("Invite code"));
      expect(invite.decoration!.helperText, inviteOnly);
    });

    testWidgets("keeps staging's words on its invite", (tester) async {
      await pumpSession(
        tester,
        signedOut,
        server: staging,
        policy: SignupPolicy.inviteOnly,
      );
      await tester.tap(find.text("I have an invite code"));
      await tester.pumpAndSettle();
      final invite = tester.widget<TextField>(field("Invite code"));
      expect(invite.decoration!.helperText, startsWith("Staging only: "));
    });

    testWidgets("isn't offered where sign-up is open, or lexe.bot can't say", (
      tester,
    ) async {
      for (final policy in const [SignupPolicy.open, null]) {
        await pumpSession(tester, signedOut, policy: policy);
        expect(find.text(inviteOnly), findsNothing);
        expect(find.text("Join the waiting list"), findsNothing);
        await tester.tap(find.text("Create an account"));
        await tester.pumpAndSettle();
        expect(field("Invite code"), findsNothing);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    });

    testWidgets("joins the address, trimmed, and answers alike whatever it "
        "is", (tester) async {
      final t = await openJoin(tester);
      expect(find.text("Join the waiting list"), findsOneWidget);
      expect(tester.widget<FilledButton>(join).onPressed, isNull);

      await tester.enterText(field("Email"), " user@example.com ");
      await tester.pump();
      await tester.tap(join);
      await tester.pumpAndSettle();
      expect(t.joined, ["user@example.com"]);
      expect(textOf(tester, "Email"), "user@example.com");
      expect(find.text(mailed), findsOneWidget);
      expect(find.text(browser), findsOneWidget);

      // The answer is about the address it was given.
      await tester.enterText(field("Email"), "other@example.com");
      await tester.pump();
      expect(find.text(mailed), findsNothing);
    });

    testWidgets("shows a refusal: an address's by its field, else under the "
        "form", (tester) async {
      final t = await openJoin(tester);
      await tester.enterText(field("Email"), "user@example.com");
      await tester.pump();
      const full = "The waiting list is full for now. Try again tomorrow.";
      t.answerJoin = (_) async =>
          const ErrorView(kind: ErrorKind.rateLimited, message: full);
      await tester.tap(join);
      await tester.pumpAndSettle();
      expect(find.text("Couldn't join"), findsOneWidget);
      expect(find.text(full), findsOneWidget);
      expect(find.text(mailed), findsNothing);

      const malformed = "That isn't an email address";
      t.answerJoin = (_) async =>
          const ErrorView(kind: ErrorKind.email, message: malformed);
      await tester.tap(join);
      await tester.pumpAndSettle();
      expect(errorOf(tester, "Email"), malformed);
      expect(find.text("Couldn't join"), findsNothing);
    });

    testWidgets("leads to the sign-up where it's open", (tester) async {
      final t = await openJoin(tester);
      const open = "Sign-up is open, so there's no waiting list.";
      t.answerJoin = (_) async =>
          const ErrorView(kind: ErrorKind.signupOpen, message: open);
      await tester.enterText(field("Email"), "user@example.com");
      await tester.pump();
      await tester.tap(join);
      await tester.pumpAndSettle();
      expect(find.text(open), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, "Create an account"));
      await tester.pumpAndSettle();
      expect(find.text("Create your account"), findsOneWidget);
    });
  });

  group("the recovery code", () {
    const code = "ABCD EFGH IJKL MNOP";

    Future<List<String>> pumpPage(WidgetTester tester, String? email) async {
      final copied = recordCopies(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RecoveryCodePage(
            store: TestStore().store,
            account: "1234 567 894",
            code: code,
            email: email,
          ),
        ),
      );
      return copied;
    }

    testWidgets("with an email: the code alone", (tester) async {
      final copied = await pumpPage(tester, "new@example.com");
      expect(
        find.text(
          "If you forget your password, this code is the only way back to your "
          "chats and files. Without the code, an account with an email can "
          "only be reset to empty. You won't see the code again.",
        ),
        findsOneWidget,
      );
      expect(find.byType(AccountNumber), findsNothing);
      expect(
        find.text("You sign in with your account number and your password."),
        findsNothing,
      );
      await tester.tap(find.text("Copy"));
      await tester.pump();
      expect(copied, [code]);
    });

    testWidgets("without: the number and the code", (tester) async {
      final copied = await pumpPage(tester, null);
      expect(find.byType(AccountNumber), findsOneWidget);
      expect(
        find.text("You sign in with your account number and your password."),
        findsOneWidget,
      );
      await tester.tap(find.text("Copy both"));
      await tester.pump();
      expect(copied, [
        "Account number: 1234567894\nRecovery code:  $code\n\nYou sign in with "
            "your account number and your password. The recovery code lets you "
            "back in if you forget your password. Anyone who has the code can "
            "read your chats. Keep the number and the code somewhere safe, "
            "such as a password manager. If you lose the code, or someone else "
            "may have seen the code, make a new code in Settings.\n",
      ]);
    });

    testWidgets("the gate shows the account's form", (tester) async {
      await pumpSession(
        tester,
        const RecoveryCodeSessionView(
          account: "1234 567 894",
          code: code,
          email: "new@example.com",
        ),
      );
      expect(find.text("Copy"), findsOneWidget);
      expect(find.byType(AccountNumber), findsNothing);
    });
  });

  group("on the fake", () {
    /// The fake can send a starting view before the one the test uses.
    Future<ClientStore> start<T extends SessionView>(
      WidgetTester tester,
      String scenario,
    ) async {
      final store = await tester.runAsync(() async => startFake(scenario));
      tall(tester);
      await tester.pumpWidget(LexeBotApp(store: store!));
      await drawUntil(
        tester,
        () => store.session.value is T,
        what: "$scenario to reach $T",
        within: const Duration(seconds: 30),
      );
      return store;
    }

    /// Enters `code`, and waits until `done` holds.
    Future<void> enter(
      WidgetTester tester,
      String code,
      bool Function() done,
    ) async {
      await tester.enterText(field("Code"), code);
      await tester.pump();
      final button = enabledButton("Create account");
      await untilShown(tester, button);
      await tester.tap(button);
      await tester.runAsync(() => until(done));
      await tester.pump();
    }

    testWidgets("signs up with an email, past a wrong code", (tester) async {
      final store = await start<SignedOutSessionView>(tester, "signed_out");
      await openForm(tester, "Create an account");
      await tester.enterText(field("Email"), "new@example.com");
      await typePasswords(tester);
      await tester.tap(find.text("Continue"));
      await drawUntil(
        tester,
        () =>
            store.session.value is AwaitingCodeSessionView &&
            field("Code").evaluate().isNotEmpty,
        what: "the sign-up code field",
      );
      expect(find.text(signUpSentTo), findsOne);

      await enter(tester, "0000-0000", () {
        final session = store.session.value;
        return session is AwaitingCodeSessionView && session.error != null;
      });
      expect(errorOf(tester, "Code"), "That code is wrong or has expired.");

      await enter(
        tester,
        "1234 5678",
        () => store.session.value is RecoveryCodeSessionView,
      );
      expect(find.text("Save your recovery code"), findsOneWidget);
      expect(find.text("Copy"), findsOneWidget);
    });

    testWidgets("lands on the sign-in form, with the notice, once the "
        "account is reset elsewhere", (tester) async {
      final store = await start<SignedOutSessionView>(
        tester,
        "reset_elsewhere",
      );
      await untilShown(tester, field("Email or account number"));
      final error = (store.session.value! as SignedOutSessionView).error!;
      expect(error.kind, ErrorKind.accountReset);
      expect(find.text(error.message), findsOneWidget);
      expect(field("Email or account number"), findsOneWidget);
    });

    testWidgets("asks for a reset link: a malformed address refused by its "
        "field, any other answered the same", (tester) async {
      await start<SignedOutSessionView>(tester, "signed_out");
      await openReset(tester);
      await tester.enterText(field("Email"), "not an address");
      await tester.pump();
      await tester.tap(find.byType(FilledButton));
      await untilShown(
        tester,
        find.byWidgetPredicate(
          (widget) =>
              widget is TextField && widget.decoration?.errorText != null,
        ),
      );

      for (final email in ["user@example.com", "nobody@example.com"]) {
        await tester.enterText(field("Email"), email);
        await tester.pump();
        await tester.tap(find.byType(FilledButton));
        await untilShown(
          tester,
          find.text(
            "If an account has this address, we've mailed a link to "
            "the address.",
          ),
        );
        expect(errorOf(tester, "Email"), isNull);
      }
    });

    testWidgets("offers the waiting list where an invite is needed, and "
        "joins it", (tester) async {
      await start<SignedOutSessionView>(tester, "invite_required");
      await untilShown(tester, find.text("lexe.bot is invite-only for now."));
      await openForm(tester, "Join the waiting list");
      await tester.enterText(field("Email"), "user@example.com");
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, "Join"));
      await untilShown(
        tester,
        find.text("Check your mail to confirm your place."),
      );
    });

    testWidgets("an email taken by the code's time goes back to the form", (
      tester,
    ) async {
      final store = await start<AwaitingCodeSessionView>(tester, "email_taken");
      await enter(
        tester,
        "1234-5678",
        () => store.session.value is SignedOutSessionView,
      );
      expect(find.text("Create your account"), findsOneWidget);
      expect(textOf(tester, "Email"), "new@example.com");
      expect(
        errorOf(tester, "Email"),
        "Another account already uses that email",
      );
    });
  });
}
