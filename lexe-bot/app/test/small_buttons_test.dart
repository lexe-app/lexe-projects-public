// The small buttons' room around their labels at each text size, in the
// app's font. These tests live apart from the others because the font stays
// loaded.

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/components.dart'
    show smallButton, smallFilled, smallOutlined, smallText;

import 'phone_width_test.dart' show phone;
import 'text_scalers.dart' show scaledBy, scalers;

/// Each small style's button around `label`, and the least room it keeps
/// over and under the label on a phone and on a desktop.
final buttons =
    <
      String,
      (Widget Function(BuildContext context, Widget label), double, double)
    >{
      "smallButton, outlined": (
        (context, label) => OutlinedButton(
          onPressed: () {},
          style: smallButton(context),
          child: label,
        ),
        11,
        7,
      ),
      "smallButton, filled": (
        (context, label) => FilledButton(
          onPressed: () {},
          style: smallButton(context),
          child: label,
        ),
        11,
        7,
      ),
      "smallOutlined": (
        (context, label) => OutlinedButton(
          onPressed: () {},
          style: smallOutlined(context),
          child: label,
        ),
        6,
        6,
      ),
      "smallOutlined with a touch target": (
        (context, label) => OutlinedButton(
          onPressed: () {},
          style: smallOutlined(context, touchTarget: true),
          child: label,
        ),
        16,
        16,
      ),
      "smallFilled": (
        (context, label) => FilledButton(
          onPressed: () {},
          style: smallFilled(context),
          child: label,
        ),
        6,
        6,
      ),
      "smallText": (
        (context, label) => TextButton(
          onPressed: () {},
          style: smallText(context),
          child: label,
        ),
        6,
        6,
      ),
    };

/// Shows a button around `label` with text at `scaler`.
Future<void> show(
  WidgetTester tester,
  Widget Function(BuildContext context, Widget label) button, {
  Widget label = const Text("Stop sharing"),
  TextScaler scaler = TextScaler.noScaling,
}) async {
  await phone(tester, size: const Size(390, 844));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      builder: scaledBy(scaler),
      home: Scaffold(
        body: Center(
          child: Builder(builder: (context) => button(context, label)),
        ),
      ),
    ),
  );
}

/// The button as it is drawn, without the margin of its tap target.
Rect drawn(WidgetTester tester) => tester.getRect(
  find.descendant(
    of: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
    matching: find.byType(Material),
  ),
);

void main() {
  const platforms = TargetPlatformVariant({
    TargetPlatform.iOS,
    TargetPlatform.macOS,
  });

  for (final MapEntry(key: name, value: (button, onPhone, onDesktop))
      in buttons.entries) {
    for (final MapEntry(key: size, value: scaler) in scalers.entries) {
      testWidgets("$name keeps room over and under its label at $size", (
        tester,
      ) async {
        await show(tester, button, scaler: scaler);
        expect(tester.takeException(), isNull);
        final around = drawn(tester);
        final label = tester.getRect(find.text("Stop sharing"));
        final room = defaultTargetPlatform == TargetPlatform.iOS
            ? onPhone
            : onDesktop;
        expect(label.top - around.top, greaterThanOrEqualTo(room - 0.1));
        expect(around.bottom - label.bottom, greaterThanOrEqualTo(room - 0.1));
      }, variant: platforms);
    }
  }

  const label = Text("Stop sharing");
  const withIcon = Row(
    mainAxisSize: MainAxisSize.min,
    spacing: 8,
    children: [Icon(LxIcons.keyboard, size: 16), label],
  );
  for (final (platform, name, label, size) in const [
    (TargetPlatform.iOS, "smallButton, outlined", label, Size(116.6, 38)),
    (TargetPlatform.iOS, "smallButton, filled", withIcon, Size(140.6, 38)),
    (TargetPlatform.iOS, "smallOutlined", label, Size(96.5, 24)),
    (
      TargetPlatform.iOS,
      "smallOutlined with a touch target",
      label,
      Size(96.5, 44),
    ),
    (TargetPlatform.iOS, "smallFilled", label, Size(96.5, 24)),
    (TargetPlatform.iOS, "smallText", label, Size(96.5, 24)),
    (TargetPlatform.macOS, "smallButton, outlined", label, Size(115.7, 30)),
    (TargetPlatform.macOS, "smallButton, filled", withIcon, Size(139.7, 30)),
    (TargetPlatform.macOS, "smallOutlined", label, Size(95.7, 24)),
    (TargetPlatform.macOS, "smallText", label, Size(95.7, 24)),
  ]) {
    final what = identical(label, withIcon) ? "$name with an icon" : name;
    testWidgets(
      "at standard text $what keeps its size on ${platform.name}",
      (tester) async {
        await show(tester, buttons[name]!.$1, label: label);
        final at = drawn(tester).size;
        expect(at.width, closeTo(size.width, 0.1));
        expect(at.height, closeTo(size.height, 0.1));
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }
}
