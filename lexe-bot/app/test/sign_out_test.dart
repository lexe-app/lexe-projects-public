// The dialog that confirms signing out: what it says you need to sign in
// again, and what keeps running once you have; and the locked page's way
// to it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ApprovalMode,
        DepositView,
        FileCache,
        KeptDepositView,
        LockedSessionView,
        ReadySessionView,
        SessionUpdate,
        SessionView,
        SettingsUpdate,
        SettingsView,
        SignOutIntent,
        WorkingDepositView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/route/signed_out.dart' show UnlockPage, confirmSignOut;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart';

const withEmail =
    "To sign back in, you'll need your password, and your email or "
    "account number.";
const withoutEmail =
    "To sign back in, you'll need your account number and password.";

/// Opens the dialog in `session`, with `settings` if they were read.
Future<TestStore> open(
  WidgetTester tester,
  SessionView session, {
  SettingsView? settings,
}) async {
  final t = TestStore();
  t.apply(SessionUpdate(session: session));
  if (settings != null) t.apply(SettingsUpdate(settings: settings));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () => confirmSignOut(context, t.store),
          child: const Text("Open"),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open"));
  await tester.pumpAndSettle();
  return t;
}

void main() {
  testWidgets("locked, the page says so as the web does, and \"Not you?\" "
      "signs out as it does", (tester) async {
    const number = "1234 567 894";
    final t = TestStore();
    t.apply(const SessionUpdate(session: LockedSessionView(account: number)));
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: UnlockPage(store: t.store, account: number),
      ),
    );
    expect(find.text("Unlock lexe.bot"), findsOneWidget);
    expect(
      find.text("Account $number is locked on this device."),
      findsOneWidget,
    );
    expect(find.text("Not you?"), findsOneWidget);
    await tester.tap(find.widgetWithText(TextButton, "Sign out"));
    await tester.pumpAndSettle();
    expect(find.text(withoutEmail), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, "Sign out"));
    await tester.pumpAndSettle();
    expect(t.dispatched, [const SignOutIntent()]);
  });

  testWidgets("with an email, it names the email or the number", (
    tester,
  ) async {
    final t = await open(
      tester,
      ReadySessionView(
        account: AccountView(
          number: readyAccount.number,
          email: "user@example.com",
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
    );
    expect(find.text(withEmail), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, "Sign out"));
    await tester.pumpAndSettle();
    expect(t.dispatched, [const SignOutIntent()]);
  });

  testWidgets("without one, or locked, it names the number", (tester) async {
    await open(tester, const ReadySessionView(account: readyAccount));
    expect(find.text(withoutEmail), findsOneWidget);
    expect(find.text(withEmail), findsNothing);

    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    await open(tester, const LockedSessionView(account: "1234 567 894"));
    expect(find.text(withoutEmail), findsOneWidget);
  });

  testWidgets("while lexe.cloud holds the key, says routines keep running", (
    tester,
  ) async {
    final expires = DateTime.now().add(const Duration(days: 30));
    final expiresAt = expires.millisecondsSinceEpoch ~/ 1000;
    SettingsView settings(DepositView deposit) => SettingsView(
      modelFixed: false,
      mode: ApprovalMode.ask,
      send: sendAsk,
      memory: true,
      about: aboutNothing,
      deposit: deposit,
      earlierDeposits: const [],
      verification: unverified,
      version: "lexe.bot 0.1.2",
    );
    final kept = KeptDepositView(expiresAt: expiresAt);
    const ready = ReadySessionView(account: readyAccount);

    await open(tester, ready, settings: settings(kept));
    final until = date_format.formatDay(expiresAt * 1000);
    expect(
      find.text(
        "$withoutEmail lexe.cloud holds Cloud's key until $until, so your "
        "routines keep running. To stop your routines, turn the routines off "
        "first.",
      ),
      findsOneWidget,
    );

    // Not while the key isn't held yet.
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    await open(tester, ready, settings: settings(const WorkingDepositView()));
    expect(find.text(withoutEmail), findsOneWidget);
  });
}
