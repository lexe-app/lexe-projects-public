// The routine form's gaps and its run options, in the app's font. These tests
// live apart from the others because the font stays loaded.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'dialog_words_test.dart' show everywhere, fields, show, type;

void main() {
  /// The gap from `above` down to `label`'s words.
  double gap(WidgetTester tester, Finder above, String label) =>
      tester.getRect(find.text(label)).top - tester.getRect(above).bottom;

  everywhere("the routine form's labels keep clear of what is over them", (
    tester,
    screen,
    scale,
  ) async {
    await show(tester, "new routine", screen, scale);
    tester.takeException();
    // A floating label shows once its field has the focus or a text.
    await type(tester, 1, screen);
    final time = find.ancestor(
      of: find.textContaining(RegExp(r"^\d+:\d\d")),
      matching: find.byType(OutlinedButton),
    );
    final drawn = find.descendant(of: time, matching: find.byType(Material));
    expect(
      gap(tester, fields.at(0), "Name (optional)"),
      greaterThanOrEqualTo(3),
    );
    expect(gap(tester, drawn, "Time zone"), greaterThanOrEqualTo(3));
  });

  everywhere("the routine form's run options are one size", (
    tester,
    screen,
    scale,
  ) async {
    await show(tester, "new routine", screen, scale);
    tester.takeException();
    final [repeatedly, once] = [
      for (final word in ["Repeatedly", "Once"])
        tester.getRect(find.text(word)).height,
    ];
    expect(once, closeTo(repeatedly, 0.1));
  });
}
