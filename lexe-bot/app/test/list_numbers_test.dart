// A numbered list's numbers fit on a line however many digits they have.
// Apart from the other tests, as the app's font, once loaded, stays.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ListItem, ListMdBlock, ParagraphMdBlock, TextInline;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts;

import 'markdown_test.dart' show pumpMarkdown;

ListItem item(String text) => ListItem(
  blocks: [
    ParagraphMdBlock(inlines: [TextInline(text: text)]),
  ],
);

void main() {
  testWidgets("a list from 9,998 numbers each item on one line", (
    tester,
  ) async {
    // The test font's digits are each a square, wider than the app's.
    final inter = FontLoader(Fonts.inter)
      ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
    await inter.load();
    await pumpMarkdown(tester, [
      ListMdBlock(start: 9998, items: [item("a"), item("b"), item("c")]),
    ]);

    final line = tester.getSize(find.text("a", findRichText: true)).height;
    for (final number in ["9998.", "9999.", "10000."]) {
      expect(tester.getSize(find.text(number)).height, line, reason: number);
    }
  });
}
