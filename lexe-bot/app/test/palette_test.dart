import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;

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
