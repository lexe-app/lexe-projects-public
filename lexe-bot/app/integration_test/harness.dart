// What the integration tests share: the app under a capturable boundary,
// waiting on the real client, and screenshots.

import 'dart:async' show Completer;
import 'dart:io' show Directory, File, Platform;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeKind, HomeView, Pays, Update;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/places.dart' show placesOf;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxBreakpoints;
import 'package:lexe_bot/updater.dart' show Updater;
import 'package:lexe_bot/widget/components.dart' show isDesktop;
import 'package:url_launcher_platform_interface/link.dart' show LinkDelegate;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show LaunchOptions, UrlLauncherPlatform;

import '../test/fake.dart' show TestSaver;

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

/// The fake, which can hold the app in a state that passes by itself, for as
/// long as a test needs it. The client queues its updates in order, so the app
/// misses no state, however slow the machine.
class FakeClient extends AppClient {
  FakeClient({required super.scenario}) : super.fake(pays: Pays.here);

  /// The updates taken from the client and not yet given to the app.
  final List<Update> _waiting = [];
  ({bool Function() at, Completer<void> released})? _hold;

  /// Holds the app in the first state from now on where `at` is true, until
  /// [release]. The client itself goes on meanwhile.
  void holdAt(bool Function() at) {
    this.release();
    this._hold = (at: at, released: Completer());
  }

  void release() {
    this._hold?.released.complete();
    this._hold = null;
  }

  /// The store asks for the next updates once it has applied the last ones, so
  /// `at` sees each state if they go to it one by one.
  @override
  Future<List<Update>> nextUpdates() async {
    if (this._waiting.isEmpty) this._waiting.addAll(await super.nextUpdates());
    while (this._hold?.at() ?? false) {
      await this._hold!.released.future;
      // Lets a test hold the next state before the app can pass it.
      await Future<void>(() {});
    }
    final count = this._hold == null ? this._waiting.length : 1;
    final next = this._waiting.take(count).toList();
    this._waiting.removeRange(0, next.length);
    return next;
  }
}

/// The app, over a store, and with an updater if given, under a boundary that
/// [Harness.shoot] captures.
class Harness {
  Harness(
    this.tester, {
    required this.themeMode,
    required this.store,
    this.updater,
  }) : _fake = null;

  /// The app over `fake`, with a saver in place of a save dialog or the share
  /// sheet.
  Harness.fake(this.tester, {required this.themeMode, required FakeClient fake})
    : _fake = fake,
      store = ClientStore.client(fake, saver: TestSaver()),
      updater = null;

  final WidgetTester tester;
  final ThemeMode themeMode;
  final ClientStore store;
  final FakeClient? _fake;
  final Updater? updater;
  final GlobalKey boundary = GlobalKey();

  /// The pages the app opened, such as Stripe's, which none of these tests
  /// opens for real.
  final RecordingLauncher launcher = RecordingLauncher();

  /// What the app said of payments, in notices that may be gone again before
  /// a slow screenshot is done.
  final List<String> said = [];

  /// Whether the Android app draws to an image yet, as it must to be
  /// captured: once a test, for every harness in it.
  static bool surfaceConverted = false;

  String get theme => this.themeMode == ThemeMode.dark ? "dark" : "light";

  bool get wide =>
      this.tester.view.physicalSize.width / this.tester.view.devicePixelRatio >=
      LxBreakpoints.wide;

  /// The first home of `kind`, if the app has one yet.
  HomeView? home(HomeKind kind) =>
      this.store.homes.value.where((home) => home.kind == kind).firstOrNull;

  Future<void> start() async {
    UrlLauncherPlatform.instance = this.launcher;
    final said = placesOf(this.store).said.listen(this.said.add);
    addTearDown(said.cancel);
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

  /// Draws a frame.
  Future<void> pump() => this.tester.pump();

  /// Lets the client's updates and the app's animations land. It draws four
  /// frames at least: where a frame takes longer than `time`, the first may
  /// start an animation, which only the later ones move.
  Future<void> settle([
    Duration time = const Duration(milliseconds: 400),
  ]) async {
    final watch = Stopwatch()..start();
    for (var frames = 0; frames < 4 || watch.elapsed < time; frames++) {
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await this.pump();
    }
  }

  /// Pumps until `done`, as the client works at its pace. Its deadline goes by
  /// the clock that the client's own waits go by: a device's date can jump
  /// ahead, as after its host slept.
  Future<void> untilThat(
    String what,
    bool Function() done, {
    Duration timeout = const Duration(seconds: 40),
  }) async {
    final watch = Stopwatch()..start();
    while (!done()) {
      if (watch.elapsed > timeout) {
        await this.shoot("failed");
        throw TestFailure("Timed out waiting for $what");
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await this.pump();
    }
  }

  /// Whether `finder` finds something. One that picks from what it finds, as
  /// `.last` does, throws while there is nothing to pick from.
  static bool finds(Finder finder) {
    try {
      return finder.evaluate().isNotEmpty;
    } on StateError {
      return false;
    } on RangeError {
      return false;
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
    () => finds(finder),
    timeout: timeout,
  );

  /// Pumps until `finder` finds nothing.
  Future<void> untilGone(
    Finder finder, {
    Duration timeout = const Duration(seconds: 40),
  }) => this.untilThat(
    "${finder.describeMatch(Plurality.many)} to go",
    () => !finds(finder),
    timeout: timeout,
  );

  /// Pumps until the app has said something with `words` in it, since the last
  /// wait for the same.
  Future<void> untilSaid(String words) async {
    bool matches(String said) => said.contains(words);
    await this.untilThat('the notice "$words"', () => this.said.any(matches));
    this.said.removeWhere(matches);
  }

  /// Taps the first of `finder`, once it takes a tap: a menu that is still
  /// opening does not.
  Future<void> tap(Finder finder) async {
    await this.untilThat(
      "${finder.describeMatch(Plurality.many)} to take a tap",
      () => finds(finder) && finder.first.hitTestable().evaluate().isNotEmpty,
    );
    await this.tester.tap(finder.first);
    await this.settle(const Duration(milliseconds: 250));
  }

  /// Long-presses `finder`, which opens a menu under the finger. The navigator
  /// then cancels the touch, as it does on a device, but a live test drops
  /// that cancel unless told to pass it on, and what was pressed would take no
  /// later tap.
  Future<void> longPress(Finder finder) async {
    final binding = this.tester.binding;
    binding.shouldPropagateDevicePointerEvents = true;
    try {
      await this.tester.longPress(finder.first);
      await this.settle();
    } finally {
      binding.shouldPropagateDevicePointerEvents = false;
    }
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
    await this.capture(File("${screenshotDir.path}/$path"));
  }

  /// Does `then` in a state that the fake leaves by itself, `what`: the first
  /// from now on where `at` is true. Does `act` first, if given, which may
  /// itself wait for what that state shows.
  ///
  /// `at` reads the store, whose updates come one by one. So it names all that
  /// the steps need of the state.
  Future<void> holdAt(
    String what,
    bool Function() at, {
    Future<void> Function()? act,
    required Future<void> Function() then,
  }) async {
    final fake = this._fake!..holdAt(at);
    try {
      await act?.call();
      await this.untilThat(what, at);
      await then();
    } finally {
      fake.release();
    }
  }

  /// Draws the app as it stands to `file`, a PNG.
  Future<void> capture(File file) async {
    final render =
        this.boundary.currentContext!.findRenderObject()!
            as RenderRepaintBoundary;
    final image = await render.toImage(
      pixelRatio: this.tester.view.devicePixelRatio,
    );
    final png = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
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
