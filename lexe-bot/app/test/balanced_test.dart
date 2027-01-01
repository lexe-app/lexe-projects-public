// `Balanced` evens a text's lines, and keeps its words whole. Apart from the
// other tests, as the app's font, once loaded, stays.

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts;
import 'package:lexe_bot/widget/components.dart' show Balanced;

/// The lines `text` shows on, at most `width` wide, balanced or not.
Future<List<String>> lines(
  WidgetTester tester,
  String text, {
  required double width,
  required bool balanced,
}) async {
  final shown = Text(
    text,
    style: Fonts.of(
      Brightness.light,
    ).fontUI.copyWith(fontSize: Fonts.size200, height: 1.4),
  );
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox(
          width: width,
          child: Align(child: balanced ? Balanced(child: shown) : shown),
        ),
      ),
    ),
  );

  // Laid out again as the paragraph was, as it doesn't tell its lines.
  final paragraph = tester.renderObject<RenderParagraph>(find.text(text));
  final painter = TextPainter(
    text: paragraph.text,
    textDirection: paragraph.textDirection,
    textScaler: paragraph.textScaler,
  )..layout(maxWidth: paragraph.constraints.maxWidth);
  addTearDown(painter.dispose);
  final lines = <String>[];
  for (var at = 0; at < text.length;) {
    final line = painter.getLineBoundary(TextPosition(offset: at));
    lines.add(line.textInside(text).trim());
    // Past the space that the line ends at, if any.
    at = line.end;
    while (at < text.length && text[at] == " ") {
      at++;
    }
  }
  return lines;
}

void main() {
  setUpAll(() async {
    // The test font's letters are each a square, wider than the app's.
    final inter = FontLoader(Fonts.inter)
      ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
    await inter.load();
  });

  testWidgets("a text's lines are of like widths", (tester) async {
    const text = "Pay this invoice from any Lightning wallet.";
    expect(await lines(tester, text, width: 260, balanced: false), [
      "Pay this invoice from any Lightning",
      "wallet.",
    ]);
    expect(await lines(tester, text, width: 260, balanced: true), [
      "Pay this invoice from",
      "any Lightning wallet.",
    ]);
  });

  // The second line is a little wider than the first, and its comma would
  // fit on the third.
  testWidgets("a word wider than the other lines stays whole", (tester) async {
    const text = "Emails the 2 guests: amy@example.com, bo@example.com";
    const whole = [
      "Emails the 2 guests:",
      "amy@example.com,",
      "bo@example.com",
    ];
    expect(await lines(tester, text, width: 253, balanced: false), whole);
    expect(await lines(tester, text, width: 253, balanced: true), whole);
  });
}
