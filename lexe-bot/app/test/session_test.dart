// The session's states that the signed-out flow, the gate and the chats
// show.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        DiscardSignUpIntent,
        ErrorKind,
        ErrorView,
        FailedSessionView,
        FileCache,
        HomesUpdate,
        OpenElsewhereSessionView,
        ReadySessionView,
        RefusedSyncState,
        ResetDeviceIntent,
        SessionStep,
        SessionTask,
        SessionUpdate,
        SessionView,
        SignedOutSessionView,
        SyncView,
        UseHereIntent,
        WorkingSessionView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/signed_out.dart' show OpenElsewherePage;
import 'package:lexe_bot/store.dart' show FakeServer, RemoteServer, Server;

import 'fixtures.dart';
import 'sign_in_test.dart' show tall;

Future<TestStore> pumpSession(
  WidgetTester tester,
  SessionView session, {
  Server server = const FakeServer(),
  VoidCallback? onRestart,
}) async {
  tall(tester);
  final t = TestStore(server: server);
  t.apply(SessionUpdate(session: session));
  await tester.pumpWidget(LexeBotApp(store: t.store, onRestart: onRestart));
  await tester.pump();
  return t;
}

const ErrorView anError = ErrorView(
  kind: ErrorKind.other,
  message: "The database is locked",
);

void main() {
  testWidgets("open elsewhere: use it here", (tester) async {
    final t = await pumpSession(tester, const OpenElsewhereSessionView());
    expect(find.byType(OpenElsewherePage), findsOneWidget);
    await tester.tap(find.text("Use here"));
    expect(t.dispatched.last, const UseHereIntent());
  });

  testWidgets("failed: says why, and starts again", (tester) async {
    var restarts = 0;
    await pumpSession(
      tester,
      const FailedSessionView(error: anError, unreadable: false),
      onRestart: () => restarts++,
    );
    expect(find.text("The database is locked"), findsOneWidget);
    expect(find.text("Reset this device"), findsNothing);
    await tester.tap(find.text("Try again"));
    expect(restarts, 1);
  });

  testWidgets("failed as unreadable: resets the device once sure", (
    tester,
  ) async {
    final t = await pumpSession(
      tester,
      const FailedSessionView(error: anError, unreadable: true),
      onRestart: () {},
    );
    int resets() => t.dispatched.whereType<ResetDeviceIntent>().length;
    final reset = find.widgetWithText(TextButton, "Reset this device");
    final dialog = find.text("Reset this device?");
    expect(find.textContaining("update lexe.bot first"), findsOneWidget);
    expect(
      tester.getTopLeft(find.text("Try again")).dy,
      lessThan(tester.getTopLeft(reset).dy),
    );

    // Cancel, by button or by Enter, as it is focused, sends nothing.
    await tester.tap(reset);
    await tester.pumpAndSettle();
    expect(dialog, findsOneWidget);
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
    await tester.tap(reset);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
    expect(resets(), 0);

    // Reset sends it once, and the button waits while it runs.
    await tester.tap(reset);
    await tester.pumpAndSettle();
    await tester.tap(find.text("Reset"));
    await tester.pumpAndSettle();
    expect(resets(), 1);
    expect(tester.widget<TextButton>(reset).onPressed, isNull);

    // A reset that failed can be tried again.
    t.apply(
      const SessionUpdate(
        session: FailedSessionView(
          error: ErrorView(kind: ErrorKind.other, message: "Disk full"),
          unreadable: true,
        ),
      ),
    );
    await tester.pump();
    expect(tester.widget<TextButton>(reset).onPressed, isNotNull);
  });

  testWidgets("failed: copies its error, by button or long press", (
    tester,
  ) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == "Clipboard.setData") {
          copied.add((call.arguments as Map)["text"] as String);
        }
        return null;
      },
    );
    await pumpSession(
      tester,
      const FailedSessionView(error: anError, unreadable: false),
    );

    await tester.tap(find.text("Copy error"));
    await tester.pump();
    expect(copied.last, "The database is locked");

    await tester.longPress(find.text("The database is locked"));
    await tester.pump();
    expect(copied.last, "Error details\nThe database is locked");
    await tester.pumpAndSettle();
  });

  testWidgets("an unfinished sign-up: discard it, or finish it", (
    tester,
  ) async {
    final t = await pumpSession(
      tester,
      const SignedOutSessionView(signUpUnfinished: true),
    );
    await tester.tap(find.text("Discard"));
    expect(t.dispatched.last, const DiscardSignUpIntent());

    await tester.tap(find.text("Finish"));
    await tester.pumpAndSettle();
    expect(find.text("Finish signing up"), findsOneWidget);
  });

  testWidgets("asks for an invite where the server does", (tester) async {
    await pumpSession(
      tester,
      const SignedOutSessionView(signUpUnfinished: false),
      server: const RemoteServer("https://staging.lexe.bot", staging: true),
    );
    await tester.tap(find.text("Create an account"));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, "Invite code"), findsOneWidget);
  });

  testWidgets("shows an invite error by its field, even on dev", (
    tester,
  ) async {
    final t = await pumpSession(
      tester,
      const SignedOutSessionView(signUpUnfinished: false),
    );
    await tester.tap(find.text("Create an account"));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, "Invite code"), findsNothing);

    t.apply(
      const SessionUpdate(
        session: SignedOutSessionView(
          signUpUnfinished: false,
          error: ErrorView(kind: ErrorKind.invite, message: "Wrong invite"),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, "Invite code"), findsOneWidget);
    expect(find.text("Wrong invite"), findsOneWidget);
  });

  testWidgets("shows the task's own steps", (tester) async {
    await pumpSession(
      tester,
      const WorkingSessionView(
        task: SessionTask.signUp,
        step: SessionStep.contacting,
        steps: [SessionStep.stretching, SessionStep.contacting],
      ),
    );
    expect(find.text("Checking your password"), findsOneWidget);
    expect(find.text("Contacting lexe.bot"), findsOneWidget);
    expect(find.text("Unlocking your account"), findsNothing);
  });

  testWidgets("names the keys' and the chats' steps as the web does", (
    tester,
  ) async {
    await pumpSession(
      tester,
      const WorkingSessionView(
        task: SessionTask.signIn,
        step: SessionStep.unlocking,
        steps: [SessionStep.unlocking, SessionStep.syncing],
      ),
    );
    expect(find.text("Unlocking your account"), findsOneWidget);
    expect(find.text("Loading your chats"), findsOneWidget);
  });

  testWidgets("a refused log is shown in the core's words", (tester) async {
    final t = await pumpSession(
      tester,
      const ReadySessionView(
        account: AccountView(
          number: "1234 567 894",
          emailRefused: false,
          changingPassword: false,
          noRecoveryCode: false,
          fileCache: FileCache.mb100,
          modelConsent: true,
          sendsFeedback: true,
          erases: false,
          erasesEntries: false,
          sync_: SyncView(
            state: RefusedSyncState(
              error: ErrorView(
                kind: ErrorKind.other,
                message:
                    "lexe.bot's server has an older copy of your chats than "
                    "this device has.",
              ),
            ),
            withheld: 0,
            forged: 0,
            firstSync: false,
          ),
        ),
      ),
    );
    t.apply(const HomesUpdate(homes: homes));
    await tester.pump();
    expect(
      find.textContaining(
        "lexe.bot's server has an older copy",
        findRichText: true,
      ),
      findsOneWidget,
    );
  });
}
