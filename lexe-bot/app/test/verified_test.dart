// The line that says Cloud's server failed a check: when it shows, and where,
// from hand-made settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        FailedCheckView,
        HomeKind,
        HostCheckView,
        PassedCheckView,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/verification.dart' show verificationIntro;
import 'package:lexe_bot/widget/panes.dart' show SectionPanes;
import 'package:lexe_bot/widget/verified.dart' show hostFailed, hostFailedText;

import 'fixtures.dart';
import 'verification_test.dart' show proof, verification;

const min = Duration(minutes: 1);

/// A check that passed `ago` before now, with a proof unless `dev`, as a
/// development build's.
HostCheckView passed(Duration ago, {bool dev = false}) => HostCheckView(
  passed: PassedCheckView(
    at: DateTime.now().subtract(ago).millisecondsSinceEpoch,
    proof: dev ? null : proof(),
  ),
);

final failure = FailedCheckView(
  at: DateTime.now().millisecondsSinceEpoch,
  error: "Timed out.",
);

/// A check that failed at last, after a pass.
final failed = HostCheckView(passed: passed(min * 5).passed, failed: failure);

/// Settings with the cloud home's last check `check`.
SettingsUpdate settings(HostCheckView check) => SettingsUpdate(
  settings: SettingsView(
    modelFixed: false,
    mode: ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: aboutNothing,
    deposit: const CheckingDepositView(),
    earlierDeposits: const [],
    verification: verification(cloudHome: check),
    version: "lexe.bot 0.1.2",
  ),
);

void main() {
  group("whether a home's host failed", () {
    test("is so only of the cloud home, after a failed check", () {
      final t = TestStore()..signIn();
      t.apply(settings(failed));
      final store = t.store;
      final [cloud, laptop] = store.homes.value;
      expect(laptop.kind, HomeKind.machine);
      expect(hostFailed(store.settings.value, cloud), isTrue);
      expect(hostFailed(store.settings.value, laptop), isFalse);
      expect(hostFailed(null, cloud), isFalse);
      t.apply(settings(HostCheckView(failed: failure)));
      expect(hostFailed(store.settings.value, cloud), isTrue);
    });

    test("isn't so after a pass, or before a check", () {
      final t = TestStore()..signIn();
      final cloud = t.store.homes.value.first;
      for (final check in [
        passed(min),
        passed(min, dev: true),
        const HostCheckView(),
      ]) {
        t.apply(settings(check));
        expect(hostFailed(t.store.settings.value, cloud), isFalse);
      }
    });
  });

  group("the failed-check line", () {
    /// The app in a wide window, signed in with the cloud home's last check
    /// `check`, and a new chat's welcome.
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

    const words = "$hostFailedText. See why";

    testWidgets("shows nothing after a pass, and a failure after a pass", (
      tester,
    ) async {
      final t = await pumpApp(tester, passed(min * 5));
      expect(find.text(words), findsNothing);
      expect(find.textContaining("Verified"), findsNothing);
      t.apply(settings(failed));
      await tester.pump();
      expect(find.text(words), findsOneWidget);
      expect(hostFailedText, "Cloud's server failed a check");
    });

    testWidgets("follows a new chat's home chooser, and opens Verification", (
      tester,
    ) async {
      await pumpApp(tester, failed);
      final chooser = tester.getRect(find.text("Runs on Cloud"));
      final line = tester.getRect(find.text(words));
      expect(line.top, greaterThan(chooser.bottom));

      await tester.tap(find.text(words));
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byType(SectionPanes),
          matching: find.text(verificationIntro),
        ),
        findsOneWidget,
      );
    });

    testWidgets("heads a chat on the cloud home, before its first message", (
      tester,
    ) async {
      final t = await pumpApp(tester, failed);
      t.openChat([userBlock("u", "Hello")]);
      await tester.pump();
      final line = tester.getRect(find.text(words));
      final hello = tester.getRect(find.text("Hello"));
      expect(line.bottom, lessThanOrEqualTo(hello.top));
      expect(find.bySemanticsLabel(words), findsOneWidget);
    });
  });
}
