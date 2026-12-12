// Logs, Dart's and Rust's, a line per event as the Lexe app prints them. A
// phone swallows Rust's stdout, so Dart pulls Rust's lines and prints them.

import 'dart:async' show unawaited;
import 'dart:io' show Platform;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:flutter/foundation.dart' show debugPrint, visibleForTesting;

/// A line's level, least severe first.
enum Level {
  trace,
  debug,
  info,
  warn,
  error;

  /// The level as a line shows it, padded so the messages line up.
  String get label => this.name.toUpperCase().padLeft(5);
}

/// The least level that Dart logs; none before [init], when Dart logs
/// nothing.
Level? _minLevel;

/// Starts the logs at the levels that `RUST_LOG` names: from the environment,
/// where the app runs from a shell; else as built, with
/// `--dart-define=RUST_LOG=<levels>`; else at `info`. A second call does
/// nothing.
void init() {
  if (_minLevel != null) return;
  final rustLog =
      Platform.environment["RUST_LOG"] ??
      const String.fromEnvironment("RUST_LOG", defaultValue: "info");
  _minLevel = levelOf(rustLog);
  app_rs.initLogs(rustLog: rustLog);
  unawaited(_printRustLogs());
}

void trace(String message) => _log(Level.trace, message);
void debug(String message) => _log(Level.debug, message);
void info(String message) => _log(Level.info, message);
void warn(String message) => _log(Level.warn, message);
void error(String message) => _log(Level.error, message);

/// Dart's level of `rustLog`. Dart can't tell which module logs a line, so
/// this is the first level that `rustLog` names for every module, as `warn`
/// in `lexe_bot=debug,warn`; `info` if it names none.
@visibleForTesting
Level levelOf(String rustLog) {
  final levels = Level.values.asNameMap();
  return rustLog
          .split(",")
          .map((target) => levels[target.toLowerCase()])
          .nonNulls
          .firstOrNull ??
      Level.info;
}

/// `1682371943.448209 D  INFO Opened`: Rust's lines read the same, but with
/// `R` for `D` and the module after the level.
@visibleForTesting
String formatLine(Level level, String message, DateTime now) {
  final secs = now.microsecondsSinceEpoch / 1e6;
  return "${secs.toStringAsFixed(6)} D ${level.label} $message";
}

void _log(Level level, String message) {
  final minLevel = _minLevel;
  if (minLevel == null || level.index < minLevel.index) return;
  debugPrint(formatLine(level, message, DateTime.now()));
}

/// Prints Rust's lines as they are ready, for as long as the app runs.
Future<void> _printRustLogs() async {
  while (true) {
    for (final line in await app_rs.nextLogs()) {
      debugPrint(line);
    }
  }
}
