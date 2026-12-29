// The account's email in Settings: shown with "Change" and "Remove", and a
// warning while mail to it isn't getting through, or "None" with "Add", and
// each step of a change or a removal, each with the password, from hand-made
// views and from the fake's.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        AwaitingCodeEmailChange,
        CancelEmailChangeIntent,
        ConfirmEmailIntent,
        ConfirmingEmailChange,
        EmailChange,
        ErrorKind,
        ErrorView,
        FileCache,
        ReadySessionView,
        RefusedEmailChange,
        RemoveEmailIntent,
        RemovingEmailChange,
        ResendEmailCodeIntent,
        SendingEmailChange,
        SessionUpdate,
        SetEmailIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/code_link.dart' show CodeLinks, CodeLinksScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore, RemoteServer;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show ErrorLine, Spinner;

import 'code_link_test.dart' show android, arrive, link, origin;
import 'fake.dart';
import 'fixtures.dart';

const hint =
    "You sign in with this email. Each sign-in with the email takes a code "
    "from your inbox.";

const undeliverable =
    "Mail to this address isn't getting through. Change the address, or "
    "notices and a reset link won't reach you.";

const typed = "hunter2 is long";

const keptNote = "Mail to this address is kept here, not sent.";
const wrong = ErrorView(kind: ErrorKind.badLogin, message: "Wrong password");

/// The account, with `email`, `change`, and mail to it `refused`.
AccountView account({
  String? email,
  EmailChange? change,
  bool refused = false,
}) => AccountView(
  number: readyAccount.number,
  email: email,
  emailChange: change,
  emailRefused: refused,
  changingPassword: false,
  noRecoveryCode: false,
  fileCache: FileCache.mb100,
  modelConsent: true,
  sendsFeedback: true,
  erases: false,
  erasesEntries: false,
  sync_: readyAccount.sync_,
);

/// Settings, as wide as the test font needs for the models' names.
Future<void> pumpSettings(
  WidgetTester tester,
  ClientStore store, {
  CodeLinks? links,
}) async {
  tester.view.physicalSize =
      const Size(1280, 1400) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: CodeLinksScope(
        links: links,
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: store, onChat: (_) {}, inDialog: true),
        ),
      ),
    ),
  );
  await tester.pump();
}

/// Shows `account` as the session's.
Future<void> show(TestStore t, WidgetTester tester, AccountView account) async {
  t.apply(SessionUpdate(session: ReadySessionView(account: account)));
  await tester.pump();
  await tester.pump();
}

Finder field(String label) => find.widgetWithText(TextField, label);

/// The editable text of the field labelled `label`.
EditableText editable(WidgetTester tester, String label) =>
    tester.widget<EditableText>(
      find.descendant(of: field(label), matching: find.byType(EditableText)),
    );

/// Whether `button` can be pressed.
bool enabled(WidgetTester tester, Finder button) =>
    tester.widget<ButtonStyleButton>(button).onPressed != null;

/// The error under the field labelled `label`.
String? errorUnder(WidgetTester tester, String label) => tester
    .widget<InputDecorator>(
      find.descendant(of: field(label), matching: find.byType(InputDecorator)),
    )
    .decoration
    .errorText;

/// Settings on the fake in `scenario`, once signed in, and its account
/// as it is now.
Future<AccountView Function()> startOn(
  WidgetTester tester,
  String scenario,
) async {
  final store = await tester.runAsync(() async {
    final store = startFake(scenario);
    await until(() => store.session.value is ReadySessionView);
    return store;
  });
  await pumpSettings(tester, store!);
  return () => (store.session.value! as ReadySessionView).account;
}

/// Makes the email new@example.com from `button`, "Add" or "Change".
Future<void> confirmNew(
  WidgetTester tester,
  AccountView Function() now,
  String button,
) async {
  await tester.tap(find.text(button));
  await tester.pump();
  await tester.enterText(field("Email"), "new@example.com");
  await tester.pump();
  await tester.tap(find.widgetWithText(FilledButton, "Send code"));
  await tester.runAsync(
    () => until(() => now().emailChange is AwaitingCodeEmailChange),
  );
  await tester.pump();
  await tester.enterText(field("Code"), "1234 5678");
  await tester.enterText(field("Password"), "correct horse");
  await tester.pump();
  await tester.tap(find.widgetWithText(FilledButton, "$button email"));
  await tester.runAsync(() => until(() => now().email == "new@example.com"));
  await tester.pump();
  expect(find.text("new@example.com"), findsOneWidget);
  expect(field("Code"), findsNothing);
}

void main() {
  testWidgets("shows the email with Change and Remove", (tester) async {
    final t = TestStore()..signIn();
    await show(t, tester, account(email: "user@example.com"));
    await pumpSettings(tester, t.store);
    expect(find.text("user@example.com"), findsOneWidget);
    expect(find.text(hint), findsOneWidget);
    expect(find.text("Change"), findsOneWidget);
    expect(find.text("Remove"), findsOneWidget);
    expect(find.text("Add"), findsNothing);
  });

  testWidgets("warns under the email while mail to it isn't getting through", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await show(t, tester, account(email: "user@example.com", refused: true));
    await pumpSettings(tester, t.store);
    final warning = find.text(undeliverable);
    expect(warning, findsOneWidget);
    final p = LxPalette.of(tester.element(warning));
    expect(tester.widget<Text>(warning).style!.color, p.warning);
    expect(
      tester.getTopLeft(warning).dy,
      greaterThan(tester.getBottomLeft(find.text("user@example.com")).dy),
    );
    expect(find.text(hint), findsOneWidget);
    expect(find.text("Change"), findsOneWidget);

    await show(t, tester, account(email: "user@example.com"));
    expect(warning, findsNothing);
    expect(find.text(hint), findsOneWidget);
  });

  testWidgets("shows None with Add", (tester) async {
    final t = TestStore()..signIn();
    await pumpSettings(tester, t.store);
    expect(find.text("None"), findsOneWidget);
    expect(find.text("Add"), findsOneWidget);
    expect(find.text(hint), findsNothing);
    expect(find.text("Remove"), findsNothing);
  });

  testWidgets("names the form as the web's dialog: to add one, or to change "
      "it", (tester) async {
    final t = TestStore()..signIn();
    await pumpSettings(tester, t.store);
    await tester.tap(find.text("Add"));
    await tester.pump();
    expect(find.text("Add an email"), findsOneWidget);
    await tester.tap(find.text("Cancel"));
    await tester.pump();

    await show(t, tester, account(email: "user@example.com"));
    await tester.tap(find.text("Change"));
    await tester.pump();
    expect(find.text("Change your email"), findsOneWidget);
    expect(find.text("Add an email"), findsNothing);
  });

  testWidgets("adds one: the address, then the code, held through each step", (
    tester,
  ) async {
    final t = TestStore(server: const RemoteServer("http://127.0.0.1:3300"))
      ..signIn();
    await pumpSettings(tester, t.store);
    await tester.tap(find.text("Add"));
    await tester.pump();

    final send = find.widgetWithText(FilledButton, "Send code");
    expect(tester.widget<FilledButton>(send).onPressed, isNull);
    await tester.enterText(field("Email"), " new@example.com ");
    await tester.pump();
    await tester.tap(send);
    expect(t.dispatched.last, const SetEmailIntent(email: "new@example.com"));

    // Sending: the address stays, and waits.
    await show(t, tester, account(change: const SendingEmailChange()));
    expect(tester.widget<TextField>(field("Email")).enabled, isFalse);
    expect(find.text(" new@example.com "), findsOneWidget);
    expect(find.byType(Spinner), findsOneWidget);

    const sentTo =
        "Enter the code we sent to new@example.com. The code works for 10 "
        "minutes.";
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
        ),
      ),
    );
    expect(find.text(sentTo), findsOneWidget);
    expect(find.text(keptNote), findsOneWidget);
    expect(
      find.text("http://127.0.0.1:3300/fake/mail?to=new%40example.com"),
      findsOneWidget,
    );
    final code = tester.widget<TextField>(field("Code"));
    expect(code.autofillHints, [AutofillHints.oneTimeCode]);
    await tester.enterText(field("Code"), "1234-5678");
    await tester.pump();

    // Add email waits for the password, hidden, as a password manager
    // fills it.
    final confirm = find.widgetWithText(FilledButton, "Add email");
    expect(enabled(tester, confirm), isFalse);
    final password = tester.widget<TextField>(field("Password"));
    expect(password.obscureText, isTrue);
    expect(password.autofillHints, [AutofillHints.password]);
    await tester.enterText(field("Password"), typed);
    await tester.pump();
    String? left;
    t.onDispatch = (_) => left = editable(tester, "Password").controller.text;
    await tester.tap(confirm);
    expect(
      t.dispatched.last,
      const ConfirmEmailIntent(code: "1234-5678", password: typed),
    );
    expect(left, isEmpty);

    // Confirming names no address, so the screen keeps the one it had.
    await show(t, tester, account(change: const ConfirmingEmailChange()));
    expect(find.text(sentTo), findsOneWidget);
    expect(find.text(keptNote), findsOneWidget);
    expect(tester.widget<TextField>(field("Code")).enabled, isFalse);

    await show(t, tester, account(email: "new@example.com"));
    expect(find.text(sentTo), findsNothing);
    expect(field("Code"), findsNothing);
    expect(find.text("new@example.com"), findsOneWidget);
    expect(find.text(hint), findsOneWidget);
  });

  testWidgets("names no page for mail the server sent", (tester) async {
    final t = TestStore(server: const RemoteServer("http://127.0.0.1:3300"))
      ..signIn();
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: false,
        ),
      ),
    );
    await pumpSettings(tester, t.store);
    expect(
      find.text(
        "Enter the code we sent to new@example.com. The code works for 10 "
        "minutes.",
      ),
      findsOneWidget,
    );
    expect(find.text(keptNote), findsNothing);
  });

  testWidgets("a wrong code shows by the code's field", (tester) async {
    final t = TestStore()..signIn();
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
        ),
      ),
    );
    await pumpSettings(tester, t.store);
    expect(find.text("Demo: the code is 1234-5678."), findsOneWidget);
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
          error: ErrorView(
            kind: ErrorKind.badCode,
            message: "That code is wrong or has expired.",
          ),
        ),
      ),
    );
    final code = tester.widget<TextField>(field("Code"));
    expect(code.decoration!.errorText, "That code is wrong or has expired.");
  });

  testWidgets("a code from its mail's link fills the code's field, and "
      "nothing is sent", (tester) async {
    android(tester);
    final links = CodeLinks(() => origin);
    await links.open();
    final t = TestStore()..signIn();
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
        ),
      ),
    );
    await pumpSettings(tester, t.store, links: links);
    await tester.enterText(field("Code"), "1111-2222");
    await tester.enterText(field("Password"), typed);
    await arrive(tester, link);
    expect(editable(tester, "Code").controller.text, "1234-5678");
    expect(editable(tester, "Password").controller.text, typed);
    expect(t.dispatched, isEmpty);
  });

  testWidgets("mails a new code, and says so until the next code sent or "
      "refusal", (tester) async {
    final t = TestStore()..signIn();
    const sent = AwaitingCodeEmailChange(
      email: "new@example.com",
      mailKept: true,
    );
    const resentNote = "A new code is on its way.";
    final resend = find.widgetWithText(TextButton, "Send a new code");
    await show(t, tester, account(change: sent));
    await pumpSettings(tester, t.store);
    await tester.enterText(field("Code"), "1111-2222");
    await tester.tap(resend);
    await tester.pump();
    expect(t.dispatched.last, const ResendEmailCodeIntent());
    expect(editable(tester, "Code").controller.text, isEmpty);
    expect(find.text(resentNote), findsOneWidget);

    const limited = ErrorView(
      kind: ErrorKind.rateLimited,
      message: "Too many codes were sent. Try again in an hour.",
    );
    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
          error: limited,
        ),
      ),
    );
    expect(find.text(resentNote), findsNothing);
    expect(find.widgetWithText(ErrorLine, limited.message), findsOneWidget);

    await show(t, tester, account(change: sent));
    await tester.tap(resend);
    await tester.pump();
    expect(find.text(resentNote), findsOneWidget);
    await tester.enterText(field("Code"), "1234-5678");
    await tester.enterText(field("Password"), typed);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, "Add email"));
    await tester.pump();
    expect(find.text(resentNote), findsNothing);

    // Off while the core takes the code.
    await show(t, tester, account(change: const ConfirmingEmailChange()));
    expect(enabled(tester, resend), isFalse);
  });

  testWidgets("a wrong password shows by its field, which is empty and "
      "focused again", (tester) async {
    final t = TestStore()..signIn();
    const sent = AwaitingCodeEmailChange(
      email: "new@example.com",
      mailKept: true,
    );
    await show(t, tester, account(change: sent));
    await pumpSettings(tester, t.store);
    await tester.enterText(field("Code"), "1234-5678");
    await tester.enterText(field("Password"), "wrong password");
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, "Add email"));
    await show(t, tester, account(change: const ConfirmingEmailChange()));

    await show(
      t,
      tester,
      account(
        change: const AwaitingCodeEmailChange(
          email: "new@example.com",
          mailKept: true,
          error: wrong,
        ),
      ),
    );
    expect(errorUnder(tester, "Password"), "Wrong password");
    expect(errorUnder(tester, "Code"), isNull);
    expect(find.byType(ErrorLine), findsNothing);
    expect(editable(tester, "Password").controller.text, isEmpty);
    expect(editable(tester, "Password").focusNode.hasFocus, isTrue);
    // The code stays as typed.
    expect(editable(tester, "Code").controller.text, "1234-5678");
  });

  testWidgets("a refused address shows by its field, others under it", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await show(t, tester, account(email: "user@example.com"));
    await pumpSettings(tester, t.store);
    await tester.tap(find.text("Change"));
    await tester.pump();
    await tester.enterText(field("Email"), "taken@example.com");

    const taken = ErrorView(
      kind: ErrorKind.email,
      message: "Another account already uses that email",
    );
    await show(
      t,
      tester,
      account(
        email: "user@example.com",
        change: const RefusedEmailChange(error: taken),
      ),
    );
    final email = tester.widget<TextField>(field("Email"));
    expect(email.decoration!.errorText, taken.message);
    expect(email.controller!.text, "taken@example.com");

    const limited = ErrorView(
      kind: ErrorKind.rateLimited,
      message: "Too many codes were sent. Try again in an hour.",
    );
    await show(
      t,
      tester,
      account(
        email: "user@example.com",
        change: const RefusedEmailChange(error: limited),
      ),
    );
    expect(find.widgetWithText(ErrorLine, limited.message), findsOneWidget);

    // Cancelling forgets the refusal.
    await tester.tap(find.text("Cancel"));
    await tester.pump();
    expect(t.dispatched.last, const CancelEmailChangeIntent());
    expect(field("Email"), findsNothing);
  });

  group("removing it", () {
    const email = "user@example.com";
    final removeButton = find.widgetWithText(FilledButton, "Remove email");
    final cancelButton = find.widgetWithText(TextButton, "Cancel");

    /// Settings, and the removal's dialog opened from it.
    Future<TestStore> open(WidgetTester tester) async {
      final t = TestStore()..signIn();
      await show(t, tester, account(email: email));
      await pumpSettings(tester, t.store);
      await tester.tap(find.text("Remove"));
      await tester.pumpAndSettle();
      return t;
    }

    testWidgets("says what signs in without it, and Cancel leaves", (
      tester,
    ) async {
      final t = await open(tester);
      expect(find.text("Remove your email?"), findsOneWidget);
      expect(
        find.text(
          "You'll sign in with your account number, 1234\u00a0567\u00a0894, "
          "and your password. Make sure you have the account number saved.",
        ),
        findsOneWidget,
      );
      await tester.tap(cancelButton);
      await tester.pumpAndSettle();
      expect(find.text("Remove your email?"), findsNothing);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("takes the password hidden, as a password manager fills it, "
        "and sends it emptied from the field", (tester) async {
      final t = await open(tester);
      final text = tester.widget<TextField>(field("Password"));
      expect(text.obscureText, isTrue);
      expect(text.autofillHints, [AutofillHints.password]);

      // Off while the field is empty.
      expect(enabled(tester, removeButton), isFalse);
      await tester.enterText(field("Password"), typed);
      await tester.pump();
      expect(enabled(tester, removeButton), isTrue);

      // Enter sends nothing: the button is pressed on purpose.
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      expect(t.dispatched, isEmpty);

      String? left;
      t.onDispatch = (_) => left = editable(tester, "Password").controller.text;
      await tester.tap(removeButton);
      await tester.pump();
      expect(t.dispatched, const [RemoveEmailIntent(password: typed)]);
      expect(left, isEmpty);
    });

    testWidgets("can't be left while it works, and closes once done", (
      tester,
    ) async {
      final t = await open(tester);
      const removing = RemovingEmailChange();
      await show(t, tester, account(email: email, change: removing));
      expect(enabled(tester, find.byType(FilledButton).last), isFalse);
      expect(enabled(tester, cancelButton), isFalse);
      expect(tester.widget<TextField>(field("Password")).enabled, isFalse);

      // Neither Escape nor a tap outside closes it.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.tapAt(const Offset(4, 4));
      await tester.pump();
      expect(find.text("Remove your email?"), findsOneWidget);

      await show(t, tester, account());
      await tester.pumpAndSettle();
      expect(find.text("Remove your email?"), findsNothing);
      expect(find.text("None"), findsOneWidget);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("says why it was refused, under the field, which is empty "
        "and focused again, until it is left", (tester) async {
      final t = await open(tester);
      await tester.enterText(field("Password"), "wrong password");
      await tester.pump();
      await tester.tap(removeButton);
      const removing = RemovingEmailChange();
      await show(t, tester, account(email: email, change: removing));
      expect(editable(tester, "Password").focusNode.hasFocus, isFalse);

      const refused = RefusedEmailChange(error: wrong);
      await show(t, tester, account(email: email, change: refused));
      await tester.pumpAndSettle();
      expect(errorUnder(tester, "Password"), "Wrong password");
      expect(editable(tester, "Password").controller.text, isEmpty);
      expect(editable(tester, "Password").focusNode.hasFocus, isTrue);
      // Said once, in the dialog.
      expect(find.text("Wrong password"), findsOneWidget);

      await tester.tap(cancelButton);
      await tester.pumpAndSettle();
      expect(t.dispatched.last, const CancelEmailChangeIntent());
    });
  });

  testWidgets("adds one on the fake", (tester) async {
    final now = await startOn(tester, "email_none");
    await confirmNew(tester, now, "Add");
  });

  testWidgets("warns on the fake until the email changes", (tester) async {
    final now = await startOn(tester, "email_undeliverable");
    expect(now().emailRefused, isTrue);
    expect(find.text(undeliverable), findsOneWidget);

    await confirmNew(tester, now, "Change");
    expect(now().emailRefused, isFalse);
    expect(find.text(undeliverable), findsNothing);
  });

  testWidgets("removes it on the fake, after a wrong password", (tester) async {
    final now = await startOn(tester, "signed_in");

    Future<void> remove(String password, bool Function() done) async {
      await tester.enterText(field("Password"), password);
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, "Remove email"));
      await tester.runAsync(() => until(done));
      await tester.pump();
      await tester.pump();
    }

    await tester.tap(find.text("Remove"));
    await tester.pumpAndSettle();
    await remove(
      "wrong password",
      () =>
          now().emailChange != null &&
          now().emailChange is! RemovingEmailChange,
    );
    expect(now().emailChange, const RefusedEmailChange(error: wrong));
    expect(find.text("Wrong password"), findsOneWidget);

    await remove("correct horse", () => now().email == null);
    await tester.pumpAndSettle();
    expect(find.text("Remove your email?"), findsNothing);
    expect(find.text("None"), findsOneWidget);
  });
}
