// Deleting the account: its entry in Settings, the confirm screen and its
// states, and the start screen once the account is gone, from hand-made views
// and from the fake's.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountDeletion,
        AccountView,
        AsleepHomeState,
        CardPayWith,
        ComebackView,
        CreditsUpdate,
        CreditsView,
        DeleteAccountIntent,
        DeletingAccountDeletion,
        DismissAccountDeletionIntent,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        FileCache,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        MemoryView,
        NeedsCodePairingState,
        NextComputer,
        NoComputerHomeState,
        PlainNewChatView,
        PlanView,
        ReadySessionView,
        RefusedAccountDeletion,
        SessionUpdate,
        SignedOutSessionView,
        StretchingAccountDeletion,
        UnpairedHomeState,
        WalletKind,
        WalletPayWith;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/delete_account.dart' show deletedLines;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show AccountNumber;

import 'credit_views.dart';
import 'fake.dart';
import 'fixtures.dart';
import 'settings_fixture.dart' show overviewSettings;

/// Nov 14, 2026, at noon in the local zone.
final now = DateTime(2026, 11, 14, 12);

/// Dec 4, 2026, at noon in the local zone, in unix seconds.
final dec4 = DateTime(2026, 12, 4, 12).millisecondsSinceEpoch ~/ 1000;

const always = "Your chats and routines, on every device.";
const cloud = "Cloud's computer and every file on that computer.";
const machine =
    "lexe.bot on your own computers stops working. The files on those "
    "computers stay.";
const card = "Your saved payment method, and the plan's renewal.";
const wallet =
    "lexe.bot's connection to your wallet. Revoke the connection in your "
    "wallet too.";

const lead = "Deleting your lexe.bot account happens now and can't be undone.";
const keeps =
    "Lexe keeps the record of your payments, under your account number "
    "alone.";

HomeView home(String id, HomeKind kind, {bool computer = true}) => HomeView(
  id: id,
  kind: kind,
  name: id,
  selected: false,
  connections: const [],
  connectors: const [],
  connect: const HomeConnectView(),
  newChat: const PlainNewChatView(suggestions: []),
  files: const HomeFilesView(changesFiles: false, hasTrash: false),
  memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
  secrets: const HomeSecretsView(kept: [], setsUses: false),
  state: switch ((kind, computer)) {
    (HomeKind.cloud, false) => const NoComputerHomeState(
      deletedAt: 0,
      next: NextComputer.whenUsed,
    ),
    (HomeKind.cloud, true) => const AsleepHomeState(),
    (HomeKind.machine, _) => const UnpairedHomeState(
      pairing: NeedsCodePairingState(),
    ),
  },
);

/// The credit, 12,345 credits, and a plan paid until Dec 4 that the Visa
/// renews, with a Lexe wallet `connected`.
CreditsView credits({bool connected = false}) => creditsView(
  null,
  plan: activePlan(dec4),
  card: visa,
  wallets: [if (connected) walletView(1, kind: WalletKind.lexe, name: "Lexe")],
  planWith: const CardPayWith(),
);

/// `t`'s account, with its deletion `deletion`.
void deletion(TestStore t, AccountDeletion? deletion) => t.apply(
  SessionUpdate(
    session: ReadySessionView(
      account: AccountView(
        number: readyAccount.number,
        emailRefused: false,
        changingPassword: false,
        noRecoveryCode: false,
        fileCache: FileCache.mb100,
        modelConsent: true,
        sendsFeedback: true,
        erases: false,
        erasesEntries: false,
        deletion: deletion,
        sync_: readyAccount.sync_,
      ),
    ),
  ),
);

const wrong = RefusedAccountDeletion(
  error: ErrorView(kind: ErrorKind.badLogin, message: "Wrong password"),
);

/// A desktop's window, tall enough to build all of Settings.
void desktop(WidgetTester tester) {
  tester.view.physicalSize =
      const Size(1280, 2400) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// Pumps a few frames, as the app's spinners never settle.
Future<void> frames(WidgetTester tester) async {
  for (var i = 0; i < 10; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// Opens Settings from the chats, then the confirm screen from it.
Future<void> openConfirm(WidgetTester tester) async {
  await tester.tap(find.byTooltip("Settings"));
  await frames(tester);
  final remove = find.text("Delete account");
  await untilShown(tester, remove);
  await tester.ensureVisible(remove);
  await tester.pump();
  await tester.tap(remove);
  await frames(tester);
}

void main() {
  group("what is deleted", () {
    List<String> lines(List<HomeView> homes, CreditsView? credits) =>
        deletedLines(homes, credits, now: now);
    const rest =
        "The rest of your plan, paid until Dec 4, which isn't "
        "refunded.";

    test("always the chats and routines", () {
      expect(lines(const [], null), [always]);
      expect(lines(const [], creditsView(null, balanceMicro: 0)), [always]);
    });

    test("a cloud home's computer, while it has one", () {
      expect(lines([home("cloud", HomeKind.cloud)], null), [always, cloud]);
      final none = home("cloud", HomeKind.cloud, computer: false);
      expect(lines([none], null), [always]);
    });

    test("one line for every machine home", () {
      final machines = [
        home("laptop", HomeKind.machine),
        home("desktop", HomeKind.machine),
      ];
      expect(lines(machines, null), [always, machine]);
    });

    test("the credit above zero, as the credit page says it", () {
      const credit = "Your balance of 12,345 credits, which isn't refunded.";
      expect(lines(const [], creditsView(null, balanceMicro: 1)), [
        always,
        credit,
      ]);
      expect(lines(const [], creditsView(null, balanceMicro: -420000)), [
        always,
      ]);
    });

    test("the rest of an active plan, and its renewal by card", () {
      CreditsView byCard(PlanView plan) => creditsView(
        null,
        balanceMicro: 0,
        plan: plan,
        card: visa,
        planWith: const CardPayWith(),
      );
      expect(lines(const [], byCard(activePlan(dec4))), [always, rest, card]);
      // A card that renews nothing, as renewal is off, is saved all the same.
      expect(lines(const [], byCard(activePlan(dec4, renews: false))), [
        always,
        rest,
        "Your saved payment method.",
      ]);
      final byWallet = creditsView(
        null,
        balanceMicro: 0,
        plan: activePlan(dec4),
        wallets: [walletView(1)],
        planWith: const WalletPayWith(id: 1),
      );
      expect(lines(const [], byWallet), [always, rest, wallet]);

      // Not paid for: ended, or due.
      final ended = planView(
        const EndedPlanStanding(
          on_: 0,
          free: false,
          comeback: ComebackView(
            months: 1,
            price: r"$25",
            paidUntil: 0,
            breaksAt: 0,
          ),
        ),
      );
      final due = duePlan(dec4);
      for (final plan in [ended, due]) {
        expect(
          lines(const [], creditsView(null, balanceMicro: 0, plan: plan)),
          [always],
        );
      }
    });

    test("the connection to each wallet", () {
      final one = creditsView(null, balanceMicro: 0, wallets: [walletView(1)]);
      expect(lines(const [], one), [always, wallet]);
      final two = creditsView(
        null,
        balanceMicro: 0,
        wallets: [walletView(1), walletView(2)],
      );
      expect(lines(const [], two), [
        always,
        "lexe.bot's connections to your wallets. Revoke the connections in "
            "your wallets too.",
      ]);
    });

    test("all of them, in order", () {
      final all = lines([
        home("cloud", HomeKind.cloud),
        home("laptop", HomeKind.machine),
      ], credits(connected: true));
      expect(all, [
        always,
        cloud,
        machine,
        "Your balance of 12,345 credits, which isn't refunded.",
        rest,
        card,
        wallet,
      ]);
    });
  });

  group("the confirm screen", () {
    /// Settings for `t`'s account, tall enough to build all of it.
    Future<void> settings(WidgetTester tester, TestStore t) async {
      tester.view.physicalSize =
          const Size(800, 3600) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(
        AppearanceScope(
          appearance: Appearance(ThemeMode.system),
          child: MaterialApp(
            theme: LxTheme.light(),
            home: SettingsPage(store: t.store, onChat: (_) {}),
          ),
        ),
      );
    }

    /// Settings, and the confirm screen opened from it.
    Future<TestStore> open(WidgetTester tester) async {
      final t = TestStore()..signIn();
      await settings(tester, t);
      await tester.tap(find.text("Delete account"));
      await tester.pumpAndSettle();
      return t;
    }

    Finder field() => find.descendant(
      of: find.byType(AlertDialog),
      matching: find.byType(TextField),
    );
    EditableText editable(WidgetTester tester) => tester.widget<EditableText>(
      find.descendant(of: field(), matching: find.byType(EditableText)),
    );
    Finder deleteButton() =>
        find.widgetWithText(FilledButton, "Delete account");
    bool enabled(WidgetTester tester, Finder button) =>
        tester.widget<ButtonStyleButton>(button).onPressed != null;

    testWidgets("is last in Settings' Account, on the page and not behind a "
        "menu", (tester) async {
      final t = TestStore()..signIn();
      await settings(tester, t);
      double at(Finder finder) => tester.getCenter(finder).dy;
      final delete = at(find.text("Delete account"));
      expect(delete, greaterThan(at(find.text("Recovery code"))));
      // The rule that ends the section, after the one that sets this apart,
      // and the next section's name.
      final rule = at(find.byType(Divider).at(1));
      expect(rule, greaterThan(delete));
      expect(at(find.text("Agent")), greaterThan(rule));

      await tester.tap(find.text("Delete account"));
      await tester.pumpAndSettle();
      expect(find.text("Delete your account"), findsOneWidget);
    });

    testWidgets("says what is deleted and what Lexe keeps", (tester) async {
      final t = await open(tester);
      t.apply(CreditsUpdate(credits: credits()));
      await tester.pump();
      expect(find.text(lead), findsOneWidget);
      expect(find.text("What is deleted"), findsOneWidget);
      final lines = deletedLines(t.store.homes.value, t.store.credits.value);
      expect(lines, hasLength(6));
      for (final line in lines) {
        expect(find.text(line), findsOneWidget, reason: line);
      }
      expect(find.text(keeps), findsOneWidget);

      // Each line follows the store.
      t.apply(CreditsUpdate(credits: credits(connected: true)));
      await tester.pump();
      expect(find.text(wallet), findsOneWidget);
    });

    testWidgets("takes the password hidden, as a password manager fills it, "
        "and sends it emptied from the field", (tester) async {
      final t = await open(tester);
      final text = tester.widget<TextField>(field());
      expect(text.obscureText, isTrue);
      expect(text.autofillHints, [AutofillHints.password]);
      expect(
        find.descendant(of: field(), matching: find.byTooltip("Show password")),
        findsOneWidget,
      );
      expect(
        find.descendant(of: field(), matching: find.text("Password")),
        findsOneWidget,
      );

      // Off while the field is empty.
      expect(enabled(tester, deleteButton()), isFalse);
      await tester.enterText(field(), "hunter2 is long");
      await tester.pump();
      expect(enabled(tester, deleteButton()), isTrue);

      // Enter sends nothing: the button is pressed on purpose.
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      expect(t.dispatched, isEmpty);

      String? left;
      t.onDispatch = (_) =>
          left = tester.widget<TextField>(field()).controller!.text;
      await tester.tap(deleteButton());
      await tester.pump();
      expect(t.dispatched, const [
        DeleteAccountIntent(password: "hunter2 is long"),
      ]);
      expect(left, isEmpty);
      expect(enabled(tester, deleteButton()), isFalse);
    });

    testWidgets("Cancel leaves, and clears a refusal", (tester) async {
      final t = await open(tester);
      deletion(t, wrong);
      await tester.pump();
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(find.text("Delete your account"), findsNothing);
      expect(t.dispatched, const [DismissAccountDeletionIntent()]);
    });

    testWidgets("can't be left while it works", (tester) async {
      final t = await open(tester);
      for (final (state, says) in const [
        (StretchingAccountDeletion(), "Checking your password…"),
        (DeletingAccountDeletion(), "Deleting your account…"),
      ]) {
        deletion(t, state);
        await tester.pump();
        expect(find.text(says), findsOneWidget);
        expect(enabled(tester, deleteButton()), isFalse);
        expect(
          enabled(tester, find.widgetWithText(TextButton, "Cancel")),
          isFalse,
        );

        // Neither Escape nor a tap outside closes it.
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.tapAt(const Offset(4, 4));
        await frames(tester);
        expect(find.text("Delete your account"), findsOneWidget, reason: says);
      }
      expect(t.dispatched, isEmpty);
    });

    testWidgets("says why it was refused, under the field, which is empty "
        "and focused again", (tester) async {
      final t = await open(tester);
      await tester.enterText(field(), "wrong password");
      await tester.pump();
      await tester.tap(deleteButton());
      await tester.pump();
      deletion(t, const StretchingAccountDeletion());
      await tester.pump();
      expect(editable(tester).focusNode.hasFocus, isFalse);

      deletion(t, wrong);
      await tester.pumpAndSettle();
      final decorator = tester.widget<InputDecorator>(
        find.descendant(of: field(), matching: find.byType(InputDecorator)),
      );
      expect(decorator.decoration.errorText, "Wrong password");
      expect(editable(tester).controller.text, isEmpty);
      expect(editable(tester).focusNode.hasFocus, isTrue);
    });
  });

  group("once the account is gone", () {
    /// The app, signed in, with the confirm screen open over Settings.
    Future<TestStore> confirming(WidgetTester tester) async {
      desktop(tester);
      final t = TestStore()
        ..signIn()
        ..apply(overviewSettings());
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await frames(tester);
      await openConfirm(tester);
      return t;
    }

    for (final message in [
      "Your account was deleted.",
      "This account was deleted.",
    ]) {
      testWidgets("shows the start screen with only a notice: $message", (
        tester,
      ) async {
        final t = await confirming(tester);
        deletion(t, const DeletingAccountDeletion());
        await tester.pump();
        t.apply(
          SessionUpdate(
            session: SignedOutSessionView(
              error: ErrorView(
                kind: ErrorKind.accountDeleted,
                message: message,
              ),
              signUpUnfinished: false,
            ),
          ),
        );
        await frames(tester);

        // A notice, not an error.
        final notice = find.text(message);
        expect(notice, findsOneWidget);
        final p = LxPalette.of(tester.element(notice));
        expect(tester.widget<Text>(notice).style?.color, p.foreground);
        expect(find.byIcon(LxIcons.error), findsNothing);
        expect(find.text("Create an account"), findsOneWidget);

        // Nothing of the account is left behind it.
        expect(find.text("Delete your account"), findsNothing);
        expect(find.text("Back to chats"), findsNothing);
        expect(find.textContaining("Look at my notes"), findsNothing);
        expect(find.byType(AccountNumber), findsNothing);
        expect(t.dispatched.whereType<DismissAccountDeletionIntent>(), isEmpty);

        // Moving on from it, it is gone.
        await tester.tap(find.text("Sign in"));
        await frames(tester);
        await tester.tap(find.byTooltip("Back"));
        await frames(tester);
        expect(find.text(message), findsNothing);
      });
    }
  });

  group("on the fake", () {
    /// The app over the fake in `scenario`, started outside the test's fake
    /// clock, which would hold its replies.
    Future<ClientStore> start(WidgetTester tester, String scenario) async {
      final store = await tester.runAsync(() async {
        final store = startFake(scenario);
        await until(() => store.session.value is ReadySessionView);
        return store;
      });
      desktop(tester);
      await tester.pumpWidget(LexeBotApp(store: store!));
      await frames(tester);
      return store;
    }

    /// Opens the confirm screen, deletes with `password`, and waits until
    /// `done` holds.
    Future<void> delete(
      WidgetTester tester,
      ClientStore store,
      String password,
      bool Function() done,
    ) async {
      if (find.text("Delete your account").evaluate().isEmpty) {
        await openConfirm(tester);
      }
      final field = find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(TextField),
      );
      await tester.enterText(field, password);
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, "Delete account"));
      await tester.runAsync(() => until(done));
      await frames(tester);
    }

    String? refusal(ClientStore store) => switch (store.session.value) {
      ReadySessionView(
        account: AccountView(deletion: RefusedAccountDeletion(:final error)),
      ) =>
        error.message,
      _ => null,
    };

    testWidgets("refuses a wrong password, then deletes", (tester) async {
      final store = await start(tester, "signed_in");
      await delete(
        tester,
        store,
        "wrong password",
        () => refusal(store) != null,
      );
      expect(refusal(store), "Wrong password");
      expect(find.text("Wrong password"), findsOneWidget);

      await delete(
        tester,
        store,
        "a long and unusual passphrase",
        () => store.session.value is SignedOutSessionView,
      );
      final session = store.session.value! as SignedOutSessionView;
      expect(session.error?.kind, ErrorKind.accountDeleted);
      expect(find.text("Your account was deleted."), findsOneWidget);
    });

    testWidgets("refuses while a payment is under way", (tester) async {
      final store = await start(tester, "delete_payment_pending");
      await delete(
        tester,
        store,
        "a long and unusual passphrase",
        () => refusal(store) != null,
      );
      const pending = "A payment is under way. Try again in a few minutes.";
      expect(refusal(store), pending);
      expect(find.text(pending), findsOneWidget);
      expect(find.text("Delete your account"), findsOneWidget);
    });

    testWidgets("says so when the account was deleted elsewhere", (
      tester,
    ) async {
      final store = await start(tester, "deleted_elsewhere");
      await tester.runAsync(
        () => until(() => store.session.value is SignedOutSessionView),
      );
      await frames(tester);
      expect(find.text("This account was deleted."), findsOneWidget);
      expect(find.text("Create an account"), findsOneWidget);
    });
  });
}
