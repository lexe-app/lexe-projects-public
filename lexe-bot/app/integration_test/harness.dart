// What the integration tests share: the app under a capturable boundary,
// waiting on the real client, and screenshots.

import 'dart:io' show Directory, File, Platform;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Pays;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxBreakpoints;
import 'package:lexe_bot/updater.dart' show Updater;
import 'package:lexe_bot/widget/components.dart' show isDesktop;
import 'package:url_launcher_platform_interface/link.dart' show LinkDelegate;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show LaunchOptions, UrlLauncherPlatform;

/// Where a desktop's screenshots go: the app's own temporary directory,
/// which `just flow` copies out of the app's sandbox. A phone's
/// go to the driver on the host.
final Directory screenshotDir = Directory(
  "${Directory.systemTemp.path}/lexe-bot-screenshots",
);

/// Sizes a desktop's window as every run shares it: 1280 by 820, or as
/// `--dart-define=LEXE_BOT_WINDOW=<width>x<height>` says, as `390x844` for
/// a phone's screens.
void sizeWindow(WidgetTester tester) {
  if (!isDesktop) return;
  const window = String.fromEnvironment(
    "LEXE_BOT_WINDOW",
    defaultValue: "1280x820",
  );
  final [width, height] = window.split("x").map(double.parse).toList();
  tester.view.physicalSize = Size(width, height) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// The themes a test runs in: light and dark, or the one that
/// `--dart-define=LEXE_BOT_THEME=<light|dark>` names.
final List<ThemeMode> themeModes = switch (const String.fromEnvironment(
  "LEXE_BOT_THEME",
)) {
  "" => [ThemeMode.light, ThemeMode.dark],
  final theme => [ThemeMode.values.byName(theme)],
};

/// The app, over the fake or a given store, and with an updater if given,
/// under a boundary that [Harness.shoot] captures.
class Harness {
  Harness(
    this.tester, {
    required this.themeMode,
    ClientStore? store,
    this.updater,
  }) : store =
           store ??
           ClientStore.client(
             AppClient.fake(scenario: "signed_out", pays: Pays.here),
           );

  final WidgetTester tester;
  final ThemeMode themeMode;
  final ClientStore store;
  final Updater? updater;
  final GlobalKey boundary = GlobalKey();

  /// The pages the app opened, such as Stripe's, which none of these tests
  /// opens for real.
  final RecordingLauncher launcher = RecordingLauncher();

  /// Whether the Android app draws to an image yet, as it must to be
  /// captured: once a test, for every harness in it.
  static bool surfaceConverted = false;

  String get theme => this.themeMode == ThemeMode.dark ? "dark" : "light";

  bool get wide =>
      this.tester.view.physicalSize.width / this.tester.view.devicePixelRatio >=
      LxBreakpoints.wide;

  Future<void> start() async {
    UrlLauncherPlatform.instance = this.launcher;
    await this.tester.pumpWidget(
      RepaintBoundary(
        key: this.boundary,
        child: LexeBotApp(
          store: this.store,
          appearance: Appearance(this.themeMode),
          updater: this.updater,
        ),
      ),
    );
    await this.settle();
  }

  /// Lets the client's updates and the app's animations land.
  Future<void> settle([
    Duration time = const Duration(milliseconds: 400),
  ]) async {
    final end = DateTime.now().add(time);
    while (DateTime.now().isBefore(end)) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await this.tester.pump();
    }
  }

  /// Pumps until `done`, as the client works at its pace.
  Future<void> untilThat(
    String what,
    bool Function() done, {
    Duration timeout = const Duration(seconds: 40),
  }) async {
    final end = DateTime.now().add(timeout);
    while (!done()) {
      if (DateTime.now().isAfter(end)) {
        await this.shoot("failed");
        throw TestFailure("Timed out waiting for $what");
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await this.tester.pump();
    }
  }

  /// Pumps until `finder` finds something.
  Future<void> until(
    Finder finder, {
    Duration timeout = const Duration(seconds: 40),
  }) => this.untilThat(
    // What it looks for: "$finder" also prints what it last found, and throws
    // if that has left the tree.
    finder.describeMatch(Plurality.many),
    () => finder.evaluate().isNotEmpty,
    timeout: timeout,
  );

  /// Pumps until `finder` finds nothing.
  Future<void> untilGone(
    Finder finder, {
    Duration timeout = const Duration(seconds: 40),
  }) => this.untilThat(
    "${finder.describeMatch(Plurality.many)} to go",
    () => finder.evaluate().isEmpty,
    timeout: timeout,
  );

  Future<void> tap(Finder finder) async {
    await this.tester.tap(finder.first);
    await this.settle(const Duration(milliseconds: 250));
  }

  /// Captures the app as `<platform>/<theme>/<name>.png`: the whole screen
  /// on a phone, through the driver, and the window's content on a desktop,
  /// whose embedder can't capture it.
  Future<void> shoot(
    String name, {
    Duration settle = const Duration(milliseconds: 500),
  }) async {
    await this.settle(settle);
    final path = "${Platform.operatingSystem}/${this.theme}/$name.png";
    if (Platform.isAndroid || Platform.isIOS) {
      final binding = IntegrationTestWidgetsFlutterBinding.instance;
      if (Platform.isAndroid && !Harness.surfaceConverted) {
        await binding.convertFlutterSurfaceToImage();
        Harness.surfaceConverted = true;
        // The binding turns the surface back as the test ends.
        addTearDown(() => Harness.surfaceConverted = false);
        await this.settle(const Duration(milliseconds: 200));
      }
      await binding.takeScreenshot(path);
      return;
    }
    final render =
        this.boundary.currentContext!.findRenderObject()!
            as RenderRepaintBoundary;
    final image = await render.toImage(
      pixelRatio: this.tester.view.devicePixelRatio,
    );
    final png = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    final file = File("${screenshotDir.path}/$path");
    await file.parent.create(recursive: true);
    await file.writeAsBytes(png!.buffer.asUint8List());
    // ignore: avoid_print
    print("screenshot: ${file.path}");
  }
}

/// Stands in for `url_launcher`'s platform: records each page the app would
/// open, in the browser or another app, and opens none.
class RecordingLauncher extends UrlLauncherPlatform {
  final List<String> opened = [];

  @override
  LinkDelegate? get linkDelegate => null;

  @override
  Future<bool> launchUrl(String url, LaunchOptions options) async {
    this.opened.add(url);
    return true;
  }
}
