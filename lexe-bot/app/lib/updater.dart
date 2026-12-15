// The Mac app's updates: Sparkle checks for them, downloads them and
// installs them, through `macos/Runner/Updater.swift`, and the app shows an
// update that is ready.

import 'dart:async' show Timer;
import 'dart:convert' show jsonDecode, jsonEncode;
import 'dart:io' show File;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show MethodCall, MethodChannel;
import 'package:lexe_bot/logger.dart' as logger;

/// What the updater is doing.
sealed class UpdateState {
  const UpdateState();
}

/// Before a check, or after one that found an update it didn't download.
final class UpdateIdle extends UpdateState {
  const UpdateIdle();
}

final class UpdateChecking extends UpdateState {
  const UpdateChecking();
}

final class UpdateDownloading extends UpdateState {
  const UpdateDownloading();
}

/// The last check found no newer version.
final class UpToDate extends UpdateState {
  const UpToDate();
}

/// Downloaded and checked: a restart installs it.
final class UpdateReady extends UpdateState {
  const UpdateReady(this.version);

  /// As releases name it: `<version>-<first 12 of its commit>`.
  final String version;
}

final class UpdateFailed extends UpdateState {
  const UpdateFailed(this.error);

  final String error;
}

/// The composers' text that a restart into an update carries, by the key of
/// each draft, and the account whose it is: none in a file that a build
/// before this one wrote.
typedef CarriedDrafts = ({String? account, Map<String, String> drafts});

/// Checks for an update of the app, downloads it, and installs it.
abstract interface class Updater {
  ValueListenable<UpdateState> get state;

  /// Checks now, unless a check is under way or an update is ready.
  void check();

  /// Installs the update that is ready and relaunches into it, keeping
  /// `carried` for the next launch: none without an account.
  Future<void> install(CarriedDrafts? carried);

  /// Forgets the drafts that an [install] kept, as the app forgot them. An
  /// app still running wasn't relaunched by that install, and the next
  /// install writes the drafts anew.
  void forgetDrafts();
}

/// Sparkle's updater, in a build that has one.
class SparkleUpdater implements Updater {
  SparkleUpdater._(this._dataDir) {
    _channel.setMethodCallHandler(this._onCall);
  }

  static const MethodChannel _channel = MethodChannel("lexe.bot/updater");

  final String _dataDir;

  @override
  final ValueNotifier<UpdateState> state = ValueNotifier(const UpdateIdle());

  /// Sparkle's updater, which keeps the drafts of [install] in `dataDir`.
  /// There is none but on macOS, in a build with a feed and a key.
  static Future<SparkleUpdater?> open(String dataDir) async {
    if (defaultTargetPlatform != TargetPlatform.macOS) return null;
    // Listens first, so no change is missed after the state read.
    final updater = SparkleUpdater._(dataDir);
    final state = await _channel.invokeMapMethod<String, String>("state");
    if (state == null) {
      _channel.setMethodCallHandler(null);
      return null;
    }
    updater.state.value = _parse(state);
    return updater;
  }

  /// The drafts that [install] kept in `dataDir`, which it forgets as it
  /// reads them. A file that names no account, from a build before this
  /// one, gives its drafts to whichever account opens first, as that build
  /// did.
  static CarriedDrafts? takeDrafts(String dataDir) {
    final file = _draftsFile(dataDir);
    if (!file.existsSync()) return null;
    try {
      return switch (jsonDecode(file.readAsStringSync())) {
        {"account": final String account, "drafts": final Map drafts} => (
          account: account,
          drafts: Map<String, String>.from(drafts),
        ),
        final Map drafts => (
          account: null,
          drafts: Map<String, String>.from(drafts),
        ),
        _ => null,
      };
    } catch (e) {
      // Its kind alone: a parse error quotes the file, drafts and all.
      final kind = e.runtimeType;
      logger.error("Couldn't read the drafts kept for the update: $kind");
      return null;
    } finally {
      file.deleteSync();
    }
  }

  /// Beside the client's database, which on macOS keeps the account's keys
  /// too, so the drafts are no less private there.
  static File _draftsFile(String dataDir) =>
      File("$dataDir/update-drafts.json");

  Future<void> _onCall(MethodCall call) async {
    if (call.method != "state") return;
    final state = (call.arguments as Map).cast<String, String>();
    this.state.value = _parse(state);
  }

  /// A state as `Updater.swift` sends it.
  static UpdateState _parse(Map<String, String> state) =>
      switch (state["kind"]) {
        "checking" => const UpdateChecking(),
        "downloading" => const UpdateDownloading(),
        "upToDate" => const UpToDate(),
        "ready" => UpdateReady(state["version"] ?? ""),
        "failed" => UpdateFailed(state["error"] ?? ""),
        _ => const UpdateIdle(),
      };

  @override
  void check() => _channel.invokeMethod<void>("check").ignore();

  @override
  Future<void> install(CarriedDrafts? carried) async {
    if (carried case (
      :final String account,
      :final drafts,
    ) when drafts.isNotEmpty) {
      final json = jsonEncode({"account": account, "drafts": drafts});
      await _draftsFile(this._dataDir).writeAsString(json, flush: true);
    } else {
      // Nor those of an earlier install, which didn't relaunch.
      this.forgetDrafts();
    }
    await _channel.invokeMethod<void>("install");
  }

  @override
  void forgetDrafts() {
    final file = _draftsFile(this._dataDir);
    if (file.existsSync()) file.deleteSync();
  }
}

/// An updater for the `design` flavor and the tests, starting in `state`.
/// A check finds an update a moment later, and downloads it another moment
/// later. An install records the drafts, and is idle after.
class FakeUpdater implements Updater {
  FakeUpdater([UpdateState state = const UpdateIdle()])
    : state = ValueNotifier(state);

  /// The version that a check finds.
  static const String version = "0.2.0-a1b2c3d4e5f6";

  /// How long each step of a check takes.
  static const Duration step = Duration(seconds: 1);

  @override
  final ValueNotifier<UpdateState> state;

  /// What each install carried, in order.
  final List<CarriedDrafts?> installs = [];

  /// How many times the app forgot the drafts.
  int forgot = 0;

  Timer? _step;

  @override
  void check() {
    if (this.state.value
        case UpdateChecking() || UpdateDownloading() || UpdateReady()) {
      return;
    }
    this.state.value = const UpdateChecking();
    this._step = Timer(step, () {
      this.state.value = const UpdateDownloading();
      this._step = Timer(step, () {
        this.state.value = const UpdateReady(version);
      });
    });
  }

  @override
  Future<void> install(CarriedDrafts? carried) async {
    this.installs.add(carried);
    this._step?.cancel();
    this.state.value = const UpdateIdle();
  }

  /// It keeps no drafts.
  @override
  void forgetDrafts() {
    this.forgot++;
  }
}
