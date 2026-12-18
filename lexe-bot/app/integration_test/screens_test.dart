// The screens of states that no scenario of the fake reaches, from views given
// to the store: the account open elsewhere, a client that failed to start, a
// wallet's charge that went unanswered, checkable or not, deleting an
// account with no plan and no credit, and the screens of a server that sends
// no mail and asks for an invite, as staging's; and the Mac app's updates,
// from a fake updater. It screenshots each, in light and in dark.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        AwaitingCodeEmailChange,
        AwaitingCodeSessionView,
        CodeTask,
        CreditsUpdate,
        CreditsView,
        ErrorKind,
        ErrorView,
        FailedSessionView,
        FileCache,
        MethodsView,
        OpenElsewhereSessionView,
        PayMethod,
        PaymentPurpose,
        PaymentView,
        ReadySessionView,
        SessionUpdate,
        SessionView,
        SignedOutSessionView,
        UnconfirmedPaymentState,
        UpdateRequiredSessionView;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show UpdateGate;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/store.dart' show RemoteServer;
import 'package:lexe_bot/updater.dart' show FakeUpdater;

import '../test/fixtures.dart';
import 'flow_test.dart' show Tour;
import 'harness.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  for (final themeMode in themeModes) {
    testWidgets("the screens no scenario reaches, ${themeMode.name}", (
      tester,
    ) async {
      sizeWindow(tester);
      final t = TestStore();
      final h = Harness(tester, themeMode: themeMode, store: t.store);

      Future<void> show(SessionView session, String name) async {
        t.apply(SessionUpdate(session: session));
        await h.settle();
        await h.shoot(name);
      }

      await h.start();
      await show(const OpenElsewhereSessionView(), "42-open-elsewhere");
      await show(
        const FailedSessionView(
          error: ErrorView(
            kind: ErrorKind.other,
            message: "The device's database couldn't be opened",
          ),
          unreadable: false,
        ),
        "43-failed",
      );

      // A top-up from the wallet, its answer lost.
      t.signIn();
      await h.settle();
      await Tour(h).openCredits();
      for (final (cantCheck, name) in [
        (false, "49-unconfirmed"),
        (true, "49-unconfirmed-cant-check"),
      ]) {
        t.apply(CreditsUpdate(credits: unconfirmed(t, cantCheck: cantCheck)));
        await h.shoot(name);
      }

      // Deleting an account with no plan and no credit.
      final tour = Tour(h);
      await h.tap(
        find.descendant(
          of: find.byType(CreditsPage),
          matching: tour.button("Close"),
        ),
      );
      await h.untilGone(find.byType(CreditsPage));
      t.apply(CreditsUpdate(credits: bare(t)));
      await tour.openDeletion();
      await h.shoot("38-delete-account-bare");
    });

    testWidgets("staging's signed-out screens, ${themeMode.name}", (
      tester,
    ) async {
      sizeWindow(tester);
      final t = TestStore(
        server: const RemoteServer("https://staging.lexe.bot", staging: true),
      );
      final h = Harness(tester, themeMode: themeMode, store: t.store);
      final tour = Tour(h);
      t.apply(
        const SessionUpdate(
          session: AwaitingCodeSessionView(
            task: CodeTask.signUp,
            email: "new+lexe@example.com",
            mailKept: true,
            flow: "flow",
            inviteMonths: 0,
            mailedAt: 0,
            passwordNeeded: false,
          ),
        ),
      );
      await h.start();
      await tour.hideKeyboard();
      await h.shoot("39-code-staging");

      // Back at the form, which asks staging's invite and says why.
      t.apply(
        const SessionUpdate(
          session: SignedOutSessionView(signUpUnfinished: false),
        ),
      );
      await h.settle();
      await tour.hideKeyboard();
      await h.shoot("39-sign-up-staging");
      await tour.press(find.text("Sign up without an email"));
      await h.shoot("39-sign-up-no-email");
      await h.tap(tour.button("Back"));
      await h.tap(find.text("Recover with a recovery code"));
      await tour.hideKeyboard();
      await h.shoot("39-recover");

      // Settings' email, its code awaited.
      t.signIn();
      t.apply(
        SessionUpdate(
          session: ReadySessionView(
            account: AccountView(
              number: readyAccount.number,
              emailChange: const AwaitingCodeEmailChange(
                email: "new+lexe@example.com",
                mailKept: true,
              ),
              emailRefused: false,
              changingPassword: false,
              noRecoveryCode: false,
              fileCache: FileCache.mb100,
              modelConsent: true,
              erases: false,
              sync_: readyAccount.sync_,
            ),
          ),
        ),
      );
      await h.settle();
      if (!h.wide) await h.tap(find.text("New chat"));
      await tour.back();
      await tour.openSettings();
      await tour.hideKeyboard();
      await h.shoot("41-email-code-staging");
    });

    testWidgets("the Mac app's updates, ${themeMode.name}", (tester) async {
      sizeWindow(tester);
      final t = TestStore();
      final updater = FakeUpdater();
      final h = Harness(
        tester,
        themeMode: themeMode,
        store: t.store,
        updater: updater,
      );

      // The must-update page, as it checks, downloads, and has the update.
      t.apply(
        const SessionUpdate(
          session: UpdateRequiredSessionView(
            message:
                "This version of lexe.bot is too old, so update lexe.bot to go "
                "on",
          ),
        ),
      );
      await h.start();
      await h.shoot("45-update-required");
      updater.check();
      await h.shoot("45-update-checking", settle: Duration.zero);
      await h.until(find.text("Downloading the update"));
      await h.shoot("45-update-downloading", settle: Duration.zero);
      await h.until(find.text("Restart to update"));
      await h.shoot("45-update-required-ready");

      // Signed in, the page of the update over the chats, once the app has
      // had no input for its quiet time.
      t.signIn();
      await h.until(
        find.text("Update ready"),
        timeout: UpdateGate.quietTime + const Duration(seconds: 40),
      );
      await h.shoot("45-update-ready");
    });
  }
}

/// `t`'s credits, with no plan and no credit.
CreditsView bare(TestStore t) {
  final credits = t.store.credits.value!;
  return CreditsView(
    balanceMicro: 0,
    balance: "0 credits",
    spendable: "0 credits",
    outOfCredit: true,
    can: credits.can,
    offer: credits.offer,
    methods: const MethodsView(wallets: []),
  );
}

/// `t`'s credits, with a top-up from the wallet whose charge went unanswered.
CreditsView unconfirmed(TestStore t, {required bool cantCheck}) {
  final credits = t.store.credits.value!;
  return CreditsView(
    balanceMicro: credits.balanceMicro,
    balance: credits.balance,
    spendable: credits.spendable,
    outOfCredit: credits.outOfCredit,
    plan: credits.plan,
    methods: credits.methods,
    can: credits.can,
    offer: credits.offer,
    payment: PaymentView(
      purpose: PaymentPurpose.topUp,
      method: PayMethod.wallet,
      price: r"$25",
      buys: "25,000 credits",
      sats: 41234,
      state: UnconfirmedPaymentState(cantCheck: cantCheck),
    ),
  );
}
