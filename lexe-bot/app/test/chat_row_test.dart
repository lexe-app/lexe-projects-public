// A chat's row in the list: its two lines sit in the middle of it.
// Apart from the other tests, as the app's fonts, once loaded, stay.

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/style.dart' show Fonts, LxPalette;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;

import 'fixtures.dart';

/// The row's tile, whose highlight fills it.
final Finder tile = find.descendant(
  of: find.byType(ChatTile),
  matching: find.byType(ListTile),
);

/// The title's line, then the subtitle's.
final Finder lines = find.descendant(of: tile, matching: find.byType(RichText));

/// Pumps the app in a wide window with text at `scale`, its one chat in the
/// list beside a new chat.
Future<TestStore> pumpRow(WidgetTester tester, {double scale = 1}) async {
  // The test font's glyphs are squares, too wide for the sidebar's header at
  // the larger text.
  final inter = FontLoader(Fonts.inter)
    ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
  await inter.load();
  final hubot = FontLoader("Hubot Sans")
    ..addFont(rootBundle.load("fonts/Hubot-Sans.ttf"));
  await hubot.load();
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final t = TestStore()..signIn();
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

void main() {
  // A desktop's rows are compact, a phone's standard.
  for (final (platform, height) in [
    (TargetPlatform.macOS, 56.0),
    (TargetPlatform.android, 64.0),
  ]) {
    for (final scale in [1.0, 1.5]) {
      testWidgets(
        "a chat's two lines are centered in its row, text x$scale",
        (tester) async {
          await pumpRow(tester, scale: scale);
          expect(lines, findsExactly(2));
          final row = tester.getRect(tile);
          final title = tester.getRect(lines.first);
          final subtitle = tester.getRect(lines.last);

          final above = title.top - row.top;
          final below = row.bottom - subtitle.bottom;
          expect(above, greaterThan(0));
          expect(above, moreOrLessEquals(below, epsilon: 0.5));
          expect(subtitle.top, greaterThanOrEqualTo(title.bottom));
          // Larger text may need a taller row.
          expect(
            row.height,
            scale == 1 ? height : greaterThanOrEqualTo(height),
          );
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(platform),
      );
    }
  }

  testWidgets("the open chat's second line takes the foreground's color", (
    tester,
  ) async {
    final t = await pumpRow(tester);
    final p = LxPalette.of(tester.element(tile));
    TextStyle style() => tester.widget<RichText>(lines.last).text.style!;
    expect(style().fontSize, Fonts.size100);
    expect(style().color, p.fgSecondary);

    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();
    expect(tester.widget<ListTile>(tile).selected, isTrue);
    expect(style().fontSize, Fonts.size100);
    expect(style().color, p.foreground);
  });
}
