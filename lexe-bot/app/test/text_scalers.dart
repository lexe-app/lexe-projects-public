// The phones' text scalers: iOS multiplies every size alike, while Android
// enlarges small type more than large.

import 'package:flutter/material.dart';

import 'address_text_test.dart' show largest;

/// Scales as Android does at its largest font size, 200%: the sizes between
/// those of its table are interpolated, and those past it are doubled at 8
/// and under, and kept as they are from 100 up.
class AndroidTextScaler extends TextScaler {
  const AndroidTextScaler();

  static const _table = [
    (8.0, 16.0),
    (10.0, 20.0),
    (12.0, 24.0),
    (14.0, 26.0),
    (18.0, 30.0),
    (20.0, 34.0),
    (24.0, 36.0),
    (30.0, 38.0),
    (100.0, 100.0),
  ];

  @override
  double scale(double fontSize) {
    if (fontSize <= _table.first.$1) return fontSize * 2;
    for (final (i, (to, scaledTo)) in _table.indexed.skip(1)) {
      if (fontSize > to) continue;
      final (from, scaledFrom) = _table[i - 1];
      final part = (fontSize - from) / (to - from);
      return scaledFrom + part * (scaledTo - scaledFrom);
    }
    return fontSize;
  }

  @override
  double get textScaleFactor => 2;
}

const android = AndroidTextScaler();

/// The standard text, and each kind of phone's largest, by what to call it.
const scalers = <String, TextScaler>{
  "1.0×": TextScaler.noScaling,
  "Android's 2.0×": android,
  "$largest×": TextScaler.linear(largest),
};

/// Draws an app's pages with `scaler`, as its `builder`.
TransitionBuilder scaledBy(TextScaler scaler) =>
    (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(textScaler: scaler),
      child: child!,
    );
