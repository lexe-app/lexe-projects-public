// The app's theme as chosen on this device.

import 'dart:io' show File;

import 'package:flutter/material.dart';
import 'package:lexe_bot/device_choice.dart' show DeviceChoice;

/// The app's theme: the system's, light or dark. The app's routes reach it
/// with [Appearance.of].
class Appearance extends DeviceChoice<ThemeMode> {
  /// A choice kept nowhere, as in tests.
  Appearance(super.value);

  /// The choice kept in `dataDir`, or the system's.
  Appearance.open(String dataDir)
    : super.open(
        File("$dataDir/appearance"),
        ThemeMode.values,
        ThemeMode.system,
      );

  static Appearance of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AppearanceScope>()!.notifier!;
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
