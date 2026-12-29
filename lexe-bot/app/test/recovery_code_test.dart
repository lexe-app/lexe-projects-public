// The recovery code in Settings: replacing it, or making an account's first,
// with the password, then the new code on the page a new account's shows on,
// sent once it is saved, from hand-made views and from the fake's.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        CancelRecoveryCodeIntent,
        ErrorKind,
        ErrorView,
        FileCache,
        ReadySessionView,
        RecoveryChange,
        RecoveryCodeSavedIntent,
        RefusedRecoveryChange,
        ReplaceRecoveryCodeIntent,
        SendingRecoveryChange,
        SessionUpdate,
        ShowingRecoveryChange,
        StretchingRecoveryChange;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/settings.dart' show RecoveryCodeSetting;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show Spinner;

import 'fake.dart' show drawUntil, startFake, until;
import 'fixtures.dart' show TestStore, readyAccount;
import 'sign_in_test.dart' show frames, tall;

const code = "ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789";
const typed = "the password";
const wrong = ErrorView(kind: ErrorKind.badLogin, message: "Wrong password");
const refused = ErrorView(
  kind: ErrorKind.rateLimited,
  message:
      "Too many attempts. Try again in a minute. The old code works until "
      "lexe.bot saves the new code.",
);
const lost = ErrorView(
  kind: ErrorKind.network,
  message:
      "Can't reach lexe.bot. Try again. lexe.bot may have saved the new code "
      "already, so keep the new code.",
);
const replaced = "New recovery code saved";
const maybeReplaced =
    "lexe.bot may have saved your new recovery code. Keep the new code, or "
    "make another code to be sure.";
const newTitle = "Save your new recovery code";

/// The account, its code changing as `change` says, and without one if
/// `noCode`.
AccountView account({RecoveryChange? change, bool noCode = false}) =>
    AccountView(
      number: readyAccount.number,
      emailRefused: false,
      changingPassword: false,
      noRecoveryCode: noCode,
      fileCache: FileCache.mb100,
      modelConsent: true,
      sendsFeedback: true,
      erases: false,
      erasesEntries: false,
      recoveryChange: change,
      sync_: readyAccount.sync_,
    );

/// The recovery code's row in Settings, as the session's account has it.
Future<void> pumpRow(WidgetTester tester, ClientStore store) async {
  tall(tester);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ListenableBuilder(
          listenable: store.session,
          builder: (_, _) => switch (store.session.value) {
            ReadySessionView(:final account) => RecoveryCodeSetting(
              store: store,
              account: account,
            ),
            _ => const SizedBox.shrink(),
          },
        ),
      ),
    ),
  );
}

/// Shows `account` as the session's.
Future<void> show(TestStore t, WidgetTester tester, AccountView account) async {
  t.apply(SessionUpdate(session: ReadySessionView(account: account)));
  await frames(tester);
}

/// Opens the replacement from the row titled `row`.
Future<void> open(WidgetTester tester, String row) async {
  await tester.tap(find.text(row));
  await tester.pumpAndSettle();
}

Finder field(String label) => find.widgetWithText(TextField, label);

final Finder make = find.widgetWithText(FilledButton, "Make a new code");

/// The password field's editable text.
EditableText editable(WidgetTester tester) => tester.widget<EditableText>(
  find.descendant(of: field("Password"), matching: find.byType(EditableText)),
);

/// Whether `button` can be pressed.
bool enabled(WidgetTester tester, Finder button) =>
    tester.widget<ButtonStyleButton>(button).onPressed != null;

/// The error under the password field.
String? errorUnder(WidgetTester tester) => tester
    .widget<InputDecorator>(
      find.descendant(
        of: field("Password"),
        matching: find.byType(InputDecorator),
      ),
    )
    .decoration
    .errorText;

/// Ticks the box that says the new code is saved, and presses `button`.
Future<void> saveWith(WidgetTester tester, String button) async {
  await tester.tap(find.text("I saved my new recovery code somewhere safe"));
  await tester.pump();
  await tester.tap(find.widgetWithText(FilledButton, button));
  await tester.pump();
}

void main() {
  testWidgets("says what replacing it does, or that the account has none", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    expect(find.text("Replace recovery code"), findsOneWidget);
    expect(
      find.text(
        "If you lost your recovery code, or someone else may have seen the "
        "code, replace the code. The old code then stops working.",
      ),
      findsOneWidget,
    );

    await show(t, tester, account(noCode: true));
    expect(find.text("Make a recovery code"), findsOneWidget);
    final warning = find.text(
      "Your old recovery code no longer works. Make a new code.",
    );
    final p = LxPalette.of(tester.element(warning));
    expect(tester.widget<Text>(warning).style!.color, p.warning);
  });

  testWidgets("sends the password, which empties, and says why it refused "
      "one", (tester) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    await open(tester, "Replace recovery code");
    expect(find.text("Replace your recovery code"), findsOneWidget);
    expect(
      find.text(
        "Enter your password to make a new code. Your old code works until you "
        "save the new code.",
      ),
      findsOneWidget,
    );
    expect(enabled(tester, make), isFalse);
    await tester.enterText(field("Password"), typed);
    await tester.pump();
    String? left;
    t.onDispatch = (_) => left = editable(tester).controller.text;
    await tester.tap(make);
    expect(t.dispatched.last, const ReplaceRecoveryCodeIntent(password: typed));
    expect(left, isEmpty);

    // Checking: the page waits, and can't be left.
    await show(t, tester, account(change: const StretchingRecoveryChange()));
    expect(find.text("Checking your password…"), findsOneWidget);
    expect(tester.widget<TextField>(field("Password")).enabled, isFalse);
    final back = find.ancestor(
      of: find.byTooltip("Back"),
      matching: find.byType(IconButton),
    );
    expect(tester.widget<IconButton>(back).onPressed, isNull);
    await Navigator.of(tester.element(make)).maybePop();
    await frames(tester);
    expect(find.text("Replace your recovery code"), findsOneWidget);

    // Refused: the empty field says why, and has the cursor again.
    await show(
      t,
      tester,
      account(change: const RefusedRecoveryChange(error: wrong)),
    );
    expect(errorUnder(tester), "Wrong password");
    expect(editable(tester).focusNode.hasFocus, isTrue);
  });

  testWidgets("shows the new code, sends it once it is saved, and closes "
      "once lexe.bot took it", (tester) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    await open(tester, "Replace recovery code");
    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(code: code, maybeTaken: false),
      ),
    );
    expect(find.text(newTitle), findsOneWidget);
    for (final group in code.split("-")) {
      expect(find.text(group), findsOneWidget);
    }
    final go = find.widgetWithText(FilledButton, "Continue");
    expect(enabled(tester, go), isFalse);
    await saveWith(tester, "Continue");
    expect(t.dispatched.last, const RecoveryCodeSavedIntent());

    // Sending: the page waits, and can't be left.
    await show(
      t,
      tester,
      account(change: const SendingRecoveryChange(code: code)),
    );
    expect(find.byType(Spinner), findsOneWidget);
    expect(enabled(tester, find.widgetWithText(TextButton, "Cancel")), isFalse);
    expect(find.byTooltip("Back"), findsNothing);

    await show(t, tester, account());
    await tester.pumpAndSettle();
    expect(find.text(newTitle), findsNothing);
    expect(find.text(replaced), findsOneWidget);
  });

  testWidgets("keeps the new code after a refused send, to send again", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    await open(tester, "Replace recovery code");
    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(code: code, maybeTaken: false),
      ),
    );
    await saveWith(tester, "Continue");
    await show(
      t,
      tester,
      account(change: const SendingRecoveryChange(code: code)),
    );
    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(
          code: code,
          error: refused,
          maybeTaken: false,
        ),
      ),
    );
    expect(find.text("Couldn't replace the recovery code"), findsOneWidget);
    expect(find.text(refused.message), findsOneWidget);
    expect(find.text(code.split("-").first), findsOneWidget);

    t.dispatched.clear();
    await tester.tap(find.widgetWithText(FilledButton, "Try again"));
    expect(t.dispatched, const [RecoveryCodeSavedIntent()]);
  });

  testWidgets("says lexe.bot may have the code after an unanswered send, "
      "and so after Close", (tester) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    await open(tester, "Replace recovery code");
    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(code: code, maybeTaken: false),
      ),
    );
    await saveWith(tester, "Continue");
    await show(
      t,
      tester,
      account(change: const SendingRecoveryChange(code: code)),
    );
    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(
          code: code,
          error: lost,
          maybeTaken: true,
        ),
      ),
    );
    expect(find.text(lost.message), findsOneWidget);
    expect(find.widgetWithText(FilledButton, "Try again"), findsOneWidget);
    expect(find.widgetWithText(TextButton, "Cancel"), findsNothing);

    t.dispatched.clear();
    await tester.tap(find.widgetWithText(TextButton, "Close"));
    await tester.pumpAndSettle();
    expect(t.dispatched, const [CancelRecoveryCodeIntent()]);
    expect(find.text(newTitle), findsNothing);

    await show(t, tester, account());
    final note = find.text(maybeReplaced);
    final p = LxPalette.of(tester.element(note));
    expect(tester.widget<Text>(note).style!.color, p.warning);
    expect(find.text(replaced), findsNothing);
  });

  testWidgets("drops the new code on Cancel or Back", (tester) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    for (final leave in [
      find.widgetWithText(TextButton, "Cancel"),
      find.byTooltip("Back"),
    ]) {
      await open(tester, "Replace recovery code");
      await show(
        t,
        tester,
        account(
          change: const ShowingRecoveryChange(code: code, maybeTaken: false),
        ),
      );
      t.dispatched.clear();
      await tester.tap(leave);
      await tester.pumpAndSettle();
      expect(t.dispatched, const [CancelRecoveryCodeIntent()]);
      expect(find.text(newTitle), findsNothing);

      await show(t, tester, account());
      expect(find.text(replaced), findsNothing);
    }
  });

  testWidgets("makes an account's first code", (tester) async {
    final t = TestStore()..signIn();
    await pumpRow(tester, t.store);
    await show(t, tester, account(noCode: true));
    await open(tester, "Make a recovery code");
    expect(find.text("Make a recovery code"), findsOneWidget);
    expect(
      find.text("Enter your password to make a new code."),
      findsOneWidget,
    );

    await show(
      t,
      tester,
      account(
        change: const ShowingRecoveryChange(code: code, maybeTaken: false),
        noCode: true,
      ),
    );
    await saveWith(tester, "Continue");
    await show(
      t,
      tester,
      account(change: const SendingRecoveryChange(code: code), noCode: true),
    );
    await show(t, tester, account());
    await tester.pumpAndSettle();
    expect(find.text("Replace recovery code"), findsOneWidget);
    expect(find.text(replaced), findsOneWidget);
  });

  testWidgets("on the fake: refuses a wrong password, then saves a new code "
      "of 8 groups", (tester) async {
    final store = await tester.runAsync(() async {
      final store = startFake("signed_in");
      await until(() => store.session.value is ReadySessionView);
      return store;
    });
    await pumpRow(tester, store!);
    RecoveryChange? change() =>
        (store.session.value! as ReadySessionView).account.recoveryChange;

    await open(tester, "Replace recovery code");
    await tester.enterText(field("Password"), "wrong password");
    await tester.pump();
    await tester.tap(make);
    await drawUntil(tester, () => change() is RefusedRecoveryChange);
    expect(errorUnder(tester), "Wrong password");

    await tester.enterText(field("Password"), typed);
    await tester.pump();
    await tester.tap(make);
    await drawUntil(tester, () => change() is ShowingRecoveryChange);
    final shown = (change()! as ShowingRecoveryChange).code;
    expect(shown, matches(RegExp(r"^([0-9A-Z]{4}-){7}[0-9A-Z]{4}$")));
    expect(find.text(newTitle), findsOneWidget);

    await saveWith(tester, "Continue");
    await drawUntil(tester, () => change() == null);
    await tester.pumpAndSettle();
    expect(find.text(newTitle), findsNothing);
    expect(find.text(replaced), findsOneWidget);
  });
}
