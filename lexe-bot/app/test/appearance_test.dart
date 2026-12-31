import 'dart:io' show Directory, File;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show SessionUpdate, SignedOutSessionView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show StringCodec, SystemChannels, SystemUiOverlayStyle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/route/settings.dart' show SettingsButton;

import 'fixtures.dart' show TestStore;
import 'settings_fixture.dart' show openSettingsRow, overviewSettings;

void main() {
  late Directory dataDir;
  setUp(() => dataDir = Directory.systemTemp.createTempSync("appearance"));
  tearDown(() => dataDir.deleteSync(recursive: true));

  File kept() => File("${dataDir.path}/appearance");

  test("keeps the theme chosen in the data directory", () {
    expect(Appearance.open(dataDir.path).value, ThemeMode.system);

    Appearance.open(dataDir.path).choose(ThemeMode.dark);
    expect(kept().readAsStringSync(), "dark");
    expect(Appearance.open(dataDir.path).value, ThemeMode.dark);

    // The system's is the default, which keeps nothing.
    Appearance.open(dataDir.path).choose(ThemeMode.system);
    expect(kept().existsSync(), isFalse);
    expect(Appearance.open(dataDir.path).value, ThemeMode.system);
  });

  testWidgets("applies the theme chosen in Settings at once", (tester) async {
    tester.platformDispatcher.platformBrightnessTestValue = Brightness.light;
    addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
    final t = TestStore()..signIn();
    t.apply(
      overviewSettings(
        rows: [
          rs.SettingsRow(
            item: const rs.AppearanceSettingsItem(),
            label: "Appearance",
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      LexeBotApp(store: t.store, appearance: Appearance.open(dataDir.path)),
    );
    await tester.pump();
    await tester.tap(find.byType(SettingsButton));
    await tester.pumpAndSettle();
    await openSettingsRow(tester, "Appearance");
    Brightness shown() =>
        Theme.of(tester.element(find.text("Dark"))).brightness;

    await tester.ensureVisible(find.text("System"));
    await tester.pumpAndSettle();
    expect(shown(), Brightness.light);
    await tester.tap(find.text("Dark"));
    await tester.pumpAndSettle();
    expect(shown(), Brightness.dark);
    expect(kept().readAsStringSync(), "dark");

    // The system's again, which is light.
    await tester.tap(find.text("System"));
    await tester.pumpAndSettle();
    expect(shown(), Brightness.light);
    expect(kept().existsSync(), isFalse);
  });

  testWidgets("a new activity gets the landing page's system bars", (
    tester,
  ) async {
    final styles = <Object?>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == "SystemChrome.setSystemUIOverlayStyle") {
        styles.add((call.arguments as Map)["statusBarIconBrightness"]);
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    Future<void> tell(AppLifecycleState state) =>
        messenger.handlePlatformMessage(
          SystemChannels.lifecycle.name,
          const StringCodec().encodeMessage("$state"),
          (_) {},
        );

    final t = TestStore()
      ..apply(
        const SessionUpdate(
          session: SignedOutSessionView(signUpUnfinished: false),
        ),
      );
    await tester.pumpWidget(
      LexeBotApp(store: t.store, appearance: Appearance(ThemeMode.light)),
    );
    await tester.pumpAndSettle();
    expect(find.text("Create an account"), findsOneWidget);
    styles.clear();

    // Android destroyed the activity, and started another.
    await tell(AppLifecycleState.detached);
    await tell(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(styles, ["${SystemUiOverlayStyle.dark.statusBarIconBrightness}"]);
  });
}
