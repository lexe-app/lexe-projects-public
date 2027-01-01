// A choice made on this device, which the app keeps in its own data directory
// and never sends.

import 'dart:io' show File, FileSystemException;

import 'package:flutter/foundation.dart' show ValueNotifier;
import 'package:lexe_bot/logger.dart' as logger;

/// One of an enum's values, as chosen on this device.
abstract class DeviceChoice<T extends Enum> extends ValueNotifier<T> {
  /// A choice kept nowhere, as in tests.
  DeviceChoice(super.value) : this._kept = null;

  /// The choice kept in `file`, or `byDefault`.
  DeviceChoice.open(File file, List<T> values, T byDefault)
    : this._kept = (file: file, byDefault: byDefault),
      super(_read(file, values) ?? byDefault);

  /// The file of the chosen value's name, absent while it is the default.
  final ({File file, T byDefault})? _kept;

  void choose(T value) {
    this.value = value;
    final kept = this._kept;
    if (kept == null) return;
    final (:file, :byDefault) = kept;
    try {
      if (value == byDefault) {
        if (file.existsSync()) file.deleteSync();
      } else {
        file.writeAsStringSync(value.name, flush: true);
      }
    } on FileSystemException catch (e) {
      // The choice still holds until the app quits.
      logger.warn("Couldn't keep the choice made on this device: $e");
    }
  }

  static T? _read<T extends Enum>(File file, List<T> values) {
    try {
      return values.asNameMap()[file.readAsStringSync()];
    } on FileSystemException {
      // None chosen yet.
      return null;
    }
  }
}
