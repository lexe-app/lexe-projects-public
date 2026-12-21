import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show GhostColor, GhostShape;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/ghost.dart' show BotGhost;

void main() {
  // MaterialApp animates a change of theme, so let it settle.
  Future<void> draw(
    WidgetTester tester,
    ThemeData theme,
    BotGhost ghost,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: theme,
        home: Center(child: ghost),
      ),
    );
    await tester.pumpAndSettle();
  }

  // Between the eyes, and in the left eye, which every ghost has where
  // lexe.bot's has it, cut out.
  const body = Offset(21.5, 22.1);
  const eye = Offset(14.6, 21.1);

  testWidgets("a bot's ghost draws each shape in its color for the theme", (
    tester,
  ) async {
    for (final shape in GhostShape.values) {
      final ghost = BotGhost(color: GhostColor.lime, shape: shape, size: 44);
      await draw(tester, LxTheme.light(), ghost);
      expect(tester.getSize(find.byType(BotGhost)), const Size.square(44));
      expect(
        find.byType(BotGhost),
        paints..path(
          color: const Color(0xff5f9205),
          includes: [body],
          excludes: [eye],
        ),
      );
    }

    const round = BotGhost(
      color: GhostColor.lime,
      shape: GhostShape.round,
      size: 44,
    );
    await draw(tester, LxTheme.dark(), round);
    expect(find.byType(BotGhost), paints..path(color: const Color(0xffa2dd5c)));
  });

  // A newer version's color draws grey, and its shape as lexe.bot's own.
  testWidgets("a ghost this version doesn't know draws as lexe.bot's", (
    tester,
  ) async {
    const unknown = BotGhost(color: null, shape: null, size: 44);
    await draw(tester, LxTheme.light(), unknown);
    expect(
      find.byType(BotGhost),
      paints..path(
        color: LxPalette.light.fgSecondary,
        includes: [body],
        excludes: [eye],
      ),
    );
  });
}
