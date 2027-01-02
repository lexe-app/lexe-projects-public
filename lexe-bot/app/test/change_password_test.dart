// The password's change in Settings: a button that opens the form, what the
// password does, and the new one typed twice, as the web asks for it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChangePasswordIntent, ErrorKind, ErrorView, PasswordChangedUpdate;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/settings.dart' show ChangePasswordForm;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fake.dart' show untilShown;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show phone;

Finder field(String label) => find.widgetWithText(TextField, label);

/// The error under the field labelled `label`.
String? errorUnder(WidgetTester tester, String label) => tester
    .widget<InputDecorator>(
      find.descendant(of: field(label), matching: find.byType(InputDecorator)),
    )
    .decoration
    .errorText;

void main() {
  testWidgets("opens from its button, says what the password does, and "
      "changes it only once the new one is typed twice alike", (tester) async {
    final t = TestStore()..signIn();
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ListView(
            children: [ChangePasswordForm(store: t.store, changing: false)],
          ),
        ),
      ),
    );
    final open = find.widgetWithText(OutlinedButton, "Change password");
    expect(field("Current password"), findsNothing);

    // Cancel closes it, empty.
    await tester.tap(open);
    await tester.pump();
    await tester.enterText(field("Current password"), "typed");
    await tester.tap(find.text("Cancel"));
    await tester.pump();
    expect(field("Current password"), findsNothing);
    await tester.tap(open);
    await tester.pump();
    expect(
      tester.widget<TextField>(field("Current password")).controller!.text,
      isEmpty,
    );
    expect(
      find.text(
        "Your password encrypts your account. Changing your password signs out "
        "your other devices, but your recovery code stays the same and your "
        "agent keeps running.",
      ),
      findsOneWidget,
    );

    const current = "the old password";
    const password = "a long and unusual passphrase";
    await tester.enterText(field("Current password"), current);
    await tester.enterText(field("New password"), password);
    // The core's verdict comes after a pause in the typing.
    await tester.pump(const Duration(milliseconds: 300));
    await untilShown(tester, find.text("Strong password"));
    await tester.enterText(field("Confirm new password"), "a long and usual");
    await tester.pump();
    expect(errorUnder(tester, "Confirm new password"), isNull);

    final change = find.widgetWithText(FilledButton, "Change password");
    await tester.tap(change);
    await tester.pump();
    expect(
      errorUnder(tester, "Confirm new password"),
      "The passwords don't match.",
    );
    expect(t.dispatched, isEmpty);

    await tester.enterText(field("Confirm new password"), password);
    await tester.pump();
    expect(errorUnder(tester, "Confirm new password"), isNull);
    await tester.tap(change);
    await tester.pump();
    expect(t.dispatched, const [
      ChangePasswordIntent(current: current, password: password),
    ]);

    // Changed, the form closes, and says so beside its button.
    t.apply(const PasswordChangedUpdate());
    await tester.pump();
    expect(find.text("Password changed"), findsOneWidget);
    expect(field("Current password"), findsNothing);
    expect(open, findsOne);

    // Opened again, it is empty.
    await tester.tap(open);
    await tester.pump();
    expect(find.text("Password changed"), findsNothing);
    for (final label in [
      "Current password",
      "New password",
      "Confirm new password",
    ]) {
      expect(
        tester.widget<TextField>(field(label)).controller!.text,
        isEmpty,
        reason: label,
      );
    }
    // The emptied field's verdict waits on its pause.
    await tester.pump(const Duration(milliseconds: 300));
  });

  for (final scale in [1.0, 3.12]) {
    testWidgets("keeps its buttons and a refusal inside a small phone, text "
        "scale $scale", (tester) async {
      await phone(tester, size: const Size(320, 568));
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      const side = 32.0;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: SingleChildScrollView(
              padding: const EdgeInsets.all(side),
              child: ChangePasswordForm(store: t.store, changing: false),
            ),
          ),
        ),
      );
      await tester.tap(find.widgetWithText(OutlinedButton, "Change password"));
      await tester.pump();
      t.apply(
        const PasswordChangedUpdate(
          error: ErrorView(kind: ErrorKind.badLogin, message: "Wrong password"),
        ),
      );
      await tester.pump();
      expect(tester.takeException(), isNull);

      for (final shown in [
        find.text("Couldn't change the password"),
        find.text("Wrong password"),
        find.widgetWithText(TextButton, "Cancel"),
        find.widgetWithText(FilledButton, "Change password"),
      ]) {
        await tester.ensureVisible(shown);
        await tester.pump();
        final rect = tester.getRect(shown);
        expect(rect.left, greaterThanOrEqualTo(side));
        expect(rect.right, lessThanOrEqualTo(320 - side));
        expect(shown.hitTestable(), findsOneWidget);
      }
      // The emptied field's verdict waits on its pause.
      await tester.pump(const Duration(milliseconds: 300));
    });
  }
}
