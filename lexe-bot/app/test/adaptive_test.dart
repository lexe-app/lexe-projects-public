// Apple's switches take the palette's foreground, on, where Flutter's would be
// system green.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;

void main() {
  test("a switch, on, is in the palette's foreground", () {
    for (final (theme, p) in [
      (LxTheme.light(), LxPalette.light),
      (LxTheme.dark(), LxPalette.dark),
    ]) {
      final apple = theme.copyWith(platform: TargetPlatform.iOS);
      final adapted = apple.getAdaptation<SwitchThemeData>()!.adapt(
        apple,
        apple.switchTheme,
      );
      const on = {WidgetState.selected};
      expect(adapted.trackColor?.resolve(on), p.foreground);
      expect(adapted.thumbColor?.resolve(on), p.background);
    }
  });
}
