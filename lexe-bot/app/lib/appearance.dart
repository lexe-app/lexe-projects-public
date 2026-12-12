// The app's theme as chosen on this device, which it keeps in its own data
// directory and never sends.

import 'dart:io' show File, FileSystemException;

import 'package:flutter/material.dart';
import 'package:lexe_bot/logger.dart' as logger;

/// The app's theme: the system's, light or dark. The app's routes reach it
/// with [Appearance.of].
class Appearance extends ValueNotifier<ThemeMode> {
  /// A choice kept nowhere, as in tests.
  Appearance(super.value) : this._file = null;

  /// The choice kept in `dataDir`, or the system's.
  factory Appearance.open(String dataDir) {
    final file = File("$dataDir/appearance");
    return Appearance._(file, _read(file));
  }

  Appearance._(this._file, super.value);

  /// "light" or "dark" while one is chosen over the system's; absent while
  /// it isn't.
  final File? _file;

  static Appearance of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AppearanceScope>()!.notifier!;

  void choose(ThemeMode mode) {
    this.value = mode;
    final file = this._file;
    if (file == null) return;
    try {
      if (mode == ThemeMode.system) {
        if (file.existsSync()) file.deleteSync();
      } else {
        file.writeAsStringSync(mode.name, flush: true);
      }
    } on FileSystemException catch (e) {
      // The choice still holds until the app quits.
      logger.warn("Couldn't keep the theme chosen: $e");
    }
  }

  static ThemeMode _read(File file) {
    try {
      return switch (file.readAsStringSync()) {
        "light" => ThemeMode.light,
        "dark" => ThemeMode.dark,
        _ => ThemeMode.system,
      };
    } on FileSystemException {
      // None chosen yet.
      return ThemeMode.system;
    }
  }
}

/// Gives [Appearance.of] its appearance, and rebuilds those that read it as
/// it changes.
class AppearanceScope extends InheritedNotifier<Appearance> {
  const AppearanceScope({
    super.key,
    required Appearance appearance,
    required super.child,
  }) : super(notifier: appearance);
}
