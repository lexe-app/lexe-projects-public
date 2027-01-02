// The steps of the picture tour, which integration_test/ runs on a device, run
// here as widget tests in a phone's window and a desktop's, so that a step that
// names what the app no longer shows fails the app's checks. They wait on the
// real client, in real time.
//
// With `--dart-define=LEXE_BOT_TOUR_SHOTS=<directory>`, which must exist, they
// write their pictures there.

import 'dart:convert' show jsonDecode;
import 'dart:io' show File;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Pays;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/components.dart' show isDesktop;

import '../integration_test/flow_test.dart' show Tour;
import '../integration_test/harness.dart' show Harness;
import '../integration_test/scenarios_test.dart' show scenarios;
import '../test/fake.dart' show TestSaver;

/// Where the app runs: a platform, its window in logical pixels, and what a
/// phone's keyboard takes of it, over the bottom bar.
enum TourWindow {
  android(TargetPlatform.android, Size(411, 914), keyboard: 305),
  smallAndroid(TargetPlatform.android, Size(320, 568), keyboard: 260),
  mac(TargetPlatform.macOS, Size(1280, 820));

  const TourWindow(this.platform, this.size, {this.keyboard = 0});

  /// The window of the phone's tests. With
  /// `--dart-define=LEXE_BOT_TOUR_SMALL=true`, it is the smallest phone's.
  static const TourWindow phone = bool.fromEnvironment("LEXE_BOT_TOUR_SMALL")
      ? smallAndroid
      : android;

  final TargetPlatform platform;
  final Size size;
  final double keyboard;
}

/// The system bars at the top and the bottom of a phone.
const double _bars = 24;

const String _shots = String.fromEnvironment("LEXE_BOT_TOUR_SHOTS");

/// Each step of the tour: the flow's two accounts, then the scenarios.
final Map<String, ({String scenario, Future<void> Function(Tour t) run})>
_steps = {
  "a new account": (scenario: "signed_out", run: (t) => t.newAccount()),
  "the seeded account": (scenario: "signed_out", run: (t) => t.seededAccount()),
  for (final MapEntry(key: scenario, value: run) in scenarios.entries)
    scenario: (scenario: scenario, run: run),
};

/// Tests part `part` of `parts` of the tour in `window`. Test files run side by
/// side and a file's tests one by one, so each part has its own file.
void testTour(TourWindow window, {required int part, required int parts}) {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(_loadFonts);

  for (final (i, MapEntry(key: name, value: step)) in _steps.entries.indexed) {
    if (i % parts != part) continue;
    testWidgets(
      "$name, ${window.name}",
      (tester) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = window.size;
        addTearDown(tester.view.reset);
        // A live test lays out at a size of its own, whatever the view's.
        await tester.binding.setSurfaceSize(window.size);
        addTearDown(() => tester.binding.setSurfaceSize(null));

        final store = ClientStore.client(
          AppClient.fake(scenario: step.scenario, pays: Pays.here),
          saver: TestSaver(),
        );
        final h = _TestHarness(tester, window: window, store: store);
        await h.start();
        await step.run(Tour(h));
      },
      variant: TargetPlatformVariant.only(window.platform),
      timeout: const Timeout(Duration(minutes: 5)),
    );
  }
}

/// Loads the app's fonts: the test font's letters are wider.
Future<void> _loadFonts() async {
  final families = jsonDecode(await rootBundle.loadString("FontManifest.json"));
  for (final family in families as List) {
    final loader = FontLoader(family["family"] as String);
    for (final font in family["fonts"] as List) {
      loader.addFont(rootBundle.load(font["asset"] as String));
    }
    await loader.load();
  }
}

/// The harness in `window`, with a phone's system bars and its keyboard, which
/// shows while a field has the focus.
class _TestHarness extends Harness {
  _TestHarness(super.tester, {required this.window, super.store})
    : super(themeMode: ThemeMode.light);

  final TourWindow window;

  @override
  Future<void> start() {
    if (!isDesktop) {
      const bars = FakeViewPadding(top: _bars, bottom: _bars);
      this.tester.view.padding = bars;
      this.tester.view.viewPadding = bars;
    }
    return super.start();
  }

  @override
  Future<void> pump() {
    if (!isDesktop) {
      final typing = this.tester.testTextInput.isVisible;
      final view = this.tester.view;
      view.viewInsets = FakeViewPadding(
        bottom: typing ? this.window.keyboard : 0,
      );
      // The keyboard covers the bottom bar, so only one of them takes room.
      view.padding = FakeViewPadding(top: _bars, bottom: typing ? 0 : _bars);
    }
    return super.pump();
  }

  @override
  Future<void> shoot(
    String name, {
    Duration settle = const Duration(milliseconds: 500),
  }) async {
    await this.settle(settle);
    if (_shots.isEmpty) return;
    await this.capture(File("$_shots/$name-${this.window.name}.png"));
  }
}
