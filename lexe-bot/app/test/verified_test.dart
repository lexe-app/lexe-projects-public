// The verified line: its words for the cloud home's last check, and where it
// shows, from hand-made settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        FailedCheckView,
        HomeKind,
        HomesUpdate,
        HostCheckView,
        PassedCheckView,
        SettingsUpdate,
        SettingsView,
        WakeStep,
        WakingHomeState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/verification.dart' show VerificationPage;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:lexe_bot/widget/verified.dart'
    show hostFailed, verifiedCheck, verifiedShown, verifiedText;

import 'fixtures.dart';
import 'verification_test.dart' show proof, verification;

final now = DateTime(2026, 12, 8, 12);
const min = Duration(minutes: 1);

/// A check that passed `ago` before the clock's time, with a proof unless
/// `dev`, as a development build's.
HostCheckView passed(Duration ago, {bool dev = false}) => HostCheckView(
  passed: PassedCheckView(
    at: DateTime.now().subtract(ago).millisecondsSinceEpoch,
    proof: dev ? null : proof(),
  ),
);

final failure = FailedCheckView(
  at: now.millisecondsSinceEpoch,
  error: "Timed out.",
);

/// Settings with the cloud home's last check `check`.
SettingsUpdate settings(HostCheckView check) => SettingsUpdate(
  settings: SettingsView(
    mode: ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: aboutNothing,
    deposit: const CheckingDepositView(),
    earlierDeposits: const [],
    verification: verification(cloudHome: check),
  ),
);

void main() {
  group("the verified line's words", () {
    String text(DateTime at, {bool short = false}) => verifiedText(
      HostCheckView(
        passed: PassedCheckView(at: at.millisecondsSinceEpoch, proof: proof()),
      ),
      short: short,
      now: now,
    );

    test("say how long ago, then at what time, then on what day", () {
      const by = "Verified by this device";
      expect(text(now), "$by just now");
      expect(text(now.subtract(const Duration(seconds: 59))), "$by just now");
      expect(text(now.subtract(min)), "$by 1 min ago");
      expect(text(now.subtract(min * 59)), "$by 59 min ago");
      expect(text(DateTime(2026, 12, 8, 8, 44)), "$by at 8:44\u202fAM");
      expect(text(DateTime(2026, 12, 7, 23, 59)), "$by on Dec 7");
      expect(text(DateTime(2025, 12, 9, 9)), "$by on Dec 9, 2025");
    });

    test("say only when, in the short form", () {
      expect(text(now.subtract(min * 5), short: true), "Verified 5 min ago");
    });

    test("say just now of a time past the clock's", () {
      expect(text(now.add(min * 5)), "Verified by this device just now");
    });

    test("say nothing before a check, or without a proof", () {
      expect(verifiedShown(const HostCheckView()), isFalse);
      expect(verifiedShown(passed(min, dev: true)), isFalse);
      expect(verifiedShown(passed(min)), isTrue);
    });

    test("say a failure after a pass, over it", () {
      for (final check in [
        HostCheckView(passed: passed(min * 5).passed, failed: failure),
        HostCheckView(
          passed: passed(min * 5, dev: true).passed,
          failed: failure,
        ),
        HostCheckView(failed: failure),
      ]) {
        expect(verifiedShown(check), isTrue);
        expect(verifiedText(check, now: now), hostFailed);
      }
      expect(hostFailed, "The host failed a check");
    });

    test("are never a computer's", () {
      final t = TestStore()..signIn();
      t.apply(settings(passed(min)));
      final store = t.store;
      final [cloud, laptop] = store.homes.value;
      expect(laptop.kind, HomeKind.machine);
      expect(verifiedCheck(store.settings.value, laptop), isNull);
      expect(verifiedCheck(store.settings.value, cloud), isNotNull);
      expect(verifiedCheck(null, cloud), isNull);
    });
  });

  group("the verified line", () {
    /// The app in a wide window, signed in with the cloud home's last check
    /// `check`: the sidebar, and a new chat's welcome.
    Future<TestStore> pumpApp(WidgetTester tester, HostCheckView check) async {
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()..signIn();
      t.apply(settings(check));
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pump();
      return t;
    }

    /// `text` within the tile of the home `name`.
    Finder inTile(String name, String text) => find.descendant(
      of: find.widgetWithText(HomeTile, name),
      matching: find.text(text),
    );

    const full = "Verified by this device 5 min ago";

    testWidgets("shows, short, under the cloud home's row, and never a "
        "computer's", (tester) async {
      await pumpApp(tester, passed(min * 5));
      expect(inTile("Cloud", "Verified 5 min ago"), findsOneWidget);
      expect(
        find.descendant(
          of: find.widgetWithText(HomeTile, "Work laptop"),
          matching: find.textContaining("Verified"),
        ),
        findsNothing,
      );
      expect(
        find.bySemanticsLabel("Verified 5 min ago. See what was checked."),
        findsOneWidget,
      );
    });

    testWidgets("gives way on the row to a wake's step", (tester) async {
      final t = await pumpApp(tester, passed(min * 5));
      t.apply(
        HomesUpdate(
          homes: cloudIn(const WakingHomeState(step: WakeStep.verifying)),
        ),
      );
      await tester.pump();
      expect(inTile("Cloud", "Verified 5 min ago"), findsNothing);
    });

    testWidgets("shows nothing without a proof, and a failure after a pass", (
      tester,
    ) async {
      final t = await pumpApp(tester, passed(min * 5, dev: true));
      expect(find.textContaining("Verified"), findsNothing);
      t.apply(
        settings(
          HostCheckView(passed: passed(min * 5).passed, failed: failure),
        ),
      );
      await tester.pump();
      expect(inTile("Cloud", hostFailed), findsOneWidget);
      expect(find.textContaining("Verified"), findsNothing);
    });

    testWidgets("follows a new chat's home chooser, and opens Verification", (
      tester,
    ) async {
      await pumpApp(tester, passed(min * 5));
      final chooser = tester.getRect(find.text("Runs on Cloud"));
      final line = tester.getRect(find.text(full));
      expect(line.top, greaterThan(chooser.bottom));

      await tester.tap(find.text(full));
      await tester.pumpAndSettle();
      expect(find.byType(VerificationPage), findsOneWidget);
    });

    testWidgets("heads a chat on the cloud home, before its first message", (
      tester,
    ) async {
      final t = await pumpApp(tester, passed(min * 5));
      t.openChat([userBlock("u", "Hello")]);
      await tester.pump();
      final line = tester.getRect(find.text(full));
      final hello = tester.getRect(find.text("Hello"));
      expect(line.bottom, lessThanOrEqualTo(hello.top));
      expect(
        find.bySemanticsLabel("$full. See what was checked."),
        findsOneWidget,
      );
    });
  });
}
