import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;

import 'accessibility_dialogs_test.dart' show alerts;
import 'fixtures.dart' show TestStore;
import 'readable_text.dart'
    show expectReadableText, minimumTextContrast, textContrast;

void main() {
  test('foreground and secondary text have sufficient contrast', () {
    for (final (theme, p) in [
      ('light', LxPalette.light),
      ('dark', LxPalette.dark),
    ]) {
      for (final (surface, background) in [
        ('page', p.background),
        ('surface and card', p.surface),
        ('sidebar', p.sidebar),
        ('sunken', p.sunken),
        ('user bubble', p.userBubble),
      ]) {
        for (final (role, color) in [
          ('foreground', p.foreground),
          ('secondary', p.fgSecondary),
        ]) {
          expect(
            textContrast(color, background),
            greaterThanOrEqualTo(minimumTextContrast),
            reason: '$theme $role on $surface',
          );
        }
      }
    }
  });

  // The button of an act that can't be undone, in each dialog that has one
  // of its own.
  for (final (brightness, p) in [
    (Brightness.light, LxPalette.light),
    (Brightness.dark, LxPalette.dark),
  ]) {
    for (final name in const [
      "destructive confirmation",
      "remove Work laptop",
      "delete account",
      "disconnect an account",
      "file changed",
    ]) {
      testWidgets('the red button is readable, ${brightness.name}, $name', (
        tester,
      ) async {
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        final open = alerts.singleWhere((alert) => alert.$1 == name).$2;
        await open(tester, TestStore()..signIn());

        final button = find.descendant(
          of: find.byType(AlertDialog),
          matching: find.byType(FilledButton),
        );
        final own = tester.widget<FilledButton>(button).style!;
        final theme = FilledButtonTheme.of(tester.element(button)).style!;
        Color resolve(
          WidgetStateProperty<Color?>? Function(ButtonStyle) of,
          Set<WidgetState> states,
        ) => (of(own)?.resolve(states) ?? of(theme)?.resolve(states))!;
        expect(resolve((style) => style.backgroundColor, {}), p.error);

        final failures = [
          for (final states in const <Set<WidgetState>>[
            {},
            {WidgetState.disabled},
            {WidgetState.focused},
            {WidgetState.hovered},
            {WidgetState.pressed},
            {WidgetState.focused, WidgetState.hovered, WidgetState.pressed},
          ])
            if (textContrast(
                  resolve((style) => style.foregroundColor, states),
                  // Each state's tint goes over the others'.
                  states
                      .where((state) => state != WidgetState.disabled)
                      .map((s) => resolve((style) => style.overlayColor, {s}))
                      .fold(
                        resolve((style) => style.backgroundColor, states),
                        (fill, tint) => Color.alphaBlend(tint, fill),
                      ),
                )
                case final ratio when ratio < minimumTextContrast)
              "${ratio.toStringAsFixed(2)}:1 in $states",
        ];
        expect(failures, isEmpty);
      });
    }
  }

  testWidgets('the text check rejects a faint caption on the page', (
    tester,
  ) async {
    const p = LxPalette.light;
    Future<void> show(Color color) => tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          backgroundColor: p.background,
          body: Text('Caption', style: TextStyle(color: color)),
        ),
      ),
    );

    await show(p.fgTertiary);
    expect(
      () => expectReadableText(tester),
      throwsA(
        isA<TestFailure>().having(
          (failure) => failure.message,
          'message',
          contains('for "Caption"'),
        ),
      ),
    );

    await show(p.fgSecondary);
    expectReadableText(tester);
  });
}
