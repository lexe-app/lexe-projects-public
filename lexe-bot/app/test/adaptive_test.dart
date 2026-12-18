// Apple's switches and radios take the palette's foreground, on, where
// Flutter's would be system green and blue.

import 'package:flutter/cupertino.dart' show CupertinoRadio;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show LxRadioTile;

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

  testWidgets(
    "a choice, checked, is in the palette's foreground",
    (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.dark(),
          home: Material(
            child: RadioGroup<int>(
              groupValue: 1,
              onChanged: (_) {},
              child: const LxRadioTile(value: 1, title: Text("One")),
            ),
          ),
        ),
      );
      final radio = tester.widget<CupertinoRadio<int>>(
        find.byType(CupertinoRadio<int>),
      );
      expect(radio.activeColor, LxPalette.dark.foreground);
      expect(radio.useCheckmarkStyle, isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );
}
