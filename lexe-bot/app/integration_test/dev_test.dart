// The real client on a dev stack of lexe.bot's servers on this machine: sign
// up, save the code, the cloud home waking, a chat whose
// agent reads a file and asks to write one, a stopped reply, locking and
// unlocking, and a second client of what the device keeps, which finds the
// account open elsewhere until the first lets go. It screenshots each step in
// light, and the chat in dark.
//
// `just flow-dev <offset> <platform>` runs it. Each run signs up
// anew, and makes a few short calls to the model, on the stack's key; the
// agent reads `notes.txt` in the stack's `data/dev-computer`.

import 'dart:io' show Directory;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        HomeState,
        OnlineHomeState,
        ReadySessionView,
        WakingHomeState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/signed_out.dart' show UnlockPage;
import 'package:lexe_bot/widget/blocks.dart' show StreamingDot;

import 'flow_test.dart' show Tour, password;
import 'harness.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  testWidgets("a new account on the dev stack", (tester) async {
    expect(cfg.flavor, "dev", reason: "Pass --flavor dev");
    sizeWindow(tester);
    final dir = await Directory.systemTemp.createTemp("lexe-bot-dev-");
    final h = Harness(
      tester,
      themeMode: ThemeMode.light,
      store: cfg.openStore(dir.path, dir.path),
    );
    await h.start();
    final t = Tour(h);
    const slow = Duration(minutes: 3);

    // --- Signing up, with no invite on dev --- //

    await h.until(find.text("Create an account"));
    await h.tap(find.text("Create an account"));
    await h.until(find.text("Create your account"));
    // Without an email, so that it needs no mailed code.
    await t.press(find.text("Sign up without an email"));
    await t.type(t.field("Password"), password);
    await t.type(t.field("Confirm password"), password);
    await h.until(find.text("Strong password"));
    await h.shoot("dev-01-sign-up");
    await t.press(find.text("Create account"));
    // Signing up may be done before the working screen is caught.
    final signedUp = find.text("Save your recovery code");
    await h.until(
      find.textContaining(RegExp("Creating your account|Save your recovery")),
      timeout: slow,
    );
    if (signedUp.evaluate().isEmpty) await h.shoot("dev-02-working");
    await h.until(signedUp, timeout: slow);
    await h.shoot("dev-03-recovery-code");
    await h.tap(find.byType(Checkbox));
    await h.tap(find.text("Continue"));
    await t.agree();

    // --- The cloud home wakes, and this client provisions it --- //

    if (!h.wide) await h.tap(find.text("New chat"));
    // A new account's first chat starts from the opening.
    await h.until(find.textContaining("Nice to meet you."), timeout: slow);
    await h.shoot("dev-04-new-chat");
    // Focusing the composer wakes the cloud home, which this client then
    // provisions. A desktop's composer has focus already.
    await h.tap(t.composerField);
    HomeState home() => h.store.selectedHome!.state;
    await h.untilThat("a wake", () => home() is! AsleepHomeState);
    if (home() is WakingHomeState) await h.shoot("dev-05-waking");
    await h.untilThat(
      "the cloud home",
      () => home() is OnlineHomeState,
      timeout: slow,
    );

    // --- A chat: a file read, and a write that waits for approval --- //

    await t.send(
      "Read notes.txt in your home, then write its first line to "
      "first-line.txt. Then answer in one short sentence.",
    );
    await h.until(find.widgetWithText(FilledButton, "Allow"), timeout: slow);
    await h.shoot("dev-06-approval");
    await h.tap(find.widgetWithText(FilledButton, "Allow"));
    // The turn ends: the composer's button no longer stops it.
    await h.untilGone(t.button("Stop"), timeout: slow);
    await h.shoot("dev-07-reply");

    // --- A reply stopped while it streams --- //

    await t.send("Write a 300-word story about tulips, without tools.");
    await h.until(find.byType(StreamingDot), timeout: slow);
    await h.tap(t.button("Stop"));
    await h.until(find.text("Stopped"), timeout: slow);
    await h.shoot("dev-08-stopped");

    // --- Locking and unlocking --- //

    await t.back();
    await t.openSettings();
    await t.showSection("This device");
    await t.scrollSettingsTo(find.text("Lock"));
    await h.tap(find.text("Lock"));
    await h.until(find.byType(UnlockPage));
    await h.shoot("dev-09-locked");
    await t.type(find.byType(TextField).first, password);
    await h.tap(find.text("Unlock"));
    // Locking closed the chat: open it again.
    final chat = find.ancestor(
      of: find.textContaining("Read notes.txt"),
      matching: find.byType(ListTile),
    );
    await h.until(chat, timeout: slow);
    await h.tap(chat);
    await h.until(find.text("Stopped"));
    await h.shoot("dev-10-unlocked");

    // --- The same chat, in dark --- //

    // The light app's menu bar goes first, as only one may be up.
    await tester.pumpWidget(const SizedBox.shrink());
    final dark = Harness(tester, themeMode: ThemeMode.dark, store: h.store);
    await dark.start();
    // A phone opens on the list of chats.
    if (!dark.wide) await dark.tap(chat);
    await dark.until(find.text("Stopped"));
    await dark.shoot("dev-10-unlocked");

    // --- A second client of what the device keeps, as another process's --- //

    await tester.pumpWidget(const SizedBox.shrink());
    final other = Harness(
      tester,
      themeMode: ThemeMode.light,
      store: cfg.openStore(dir.path, dir.path),
    );
    await other.start();
    await other.until(find.text("lexe.bot is open elsewhere"), timeout: slow);
    await other.shoot("dev-11-open-elsewhere");
    // It tries for a while, but the first client holds the account.
    await other.tap(find.text("Use here"));
    await other.until(
      t.text("still open in another tab or window"),
      timeout: slow,
    );
    await other.shoot("dev-12-still-open");
    // Once the first lets go, the second opens the account, unlocked.
    h.store.close();
    await other.tap(find.text("Use here"));
    await other.untilThat(
      "the account",
      () => other.store.session.value is ReadySessionView,
    );
    await other.shoot("dev-13-used-here");
  }, timeout: const Timeout(Duration(minutes: 20)));
}
