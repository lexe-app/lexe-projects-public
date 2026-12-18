// A pager of 100 pages fits a phone 320 wide. Apart from the other tests, as
// the app's font, once loaded, stays.

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderFittedBox, RenderParagraph;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts, LxTheme, Space;
import 'package:lexe_bot/widget/pager.dart' show Pager;

void main() {
  testWidgets("a pager of 100 pages fits a phone 320 wide on one row, "
      "nothing cut", (tester) async {
    // The test font's digits are each a square, wider than the app's.
    final inter = FontLoader(Fonts.inter)
      ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
    await inter.load();
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    // Pages 4 and 97 show the most numbers, six and a run left out, 97 the
    // widest digits; page 50, a middle page, five and two runs.
    for (final page in [1, 4, 50, 97, 100]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: Padding(
              // As wide as the Files page's list, with its rows' glyphs as
              // far in as a phone has them.
              padding: const EdgeInsets.symmetric(horizontal: Space.s400),
              child: Center(
                child: Pager(
                  page: page,
                  count: 100,
                  start: 20.2,
                  end: 21.4,
                  onPage: (_) {},
                ),
              ),
            ),
          ),
        ),
      );
      final why = "page $page";
      expect(tester.takeException(), isNull, reason: why);
      final pager = tester.getRect(find.byType(Pager));
      expect(pager.width, 320 - 2 * Space.s400, reason: why);

      // Each tap area at least 32 by 32, within the pager, on one row.
      final buttons = find.descendant(
        of: find.byType(Pager),
        matching: find.byType(TextButton),
      );
      expect(buttons, findsAtLeast(4), reason: why);
      for (final button in buttons.evaluate()) {
        final rect = tester.getRect(find.byWidget(button.widget));
        expect(rect.width, greaterThanOrEqualTo(32), reason: why);
        expect(rect.height, greaterThanOrEqualTo(32), reason: why);
        expect(rect.center.dy, closeTo(pager.center.dy, 0.01), reason: why);
        expect(rect.left, greaterThanOrEqualTo(pager.left), reason: why);
        expect(rect.right, lessThanOrEqualTo(pager.right), reason: why);
      }

      // Each number and "…" whole, in order, none over another.
      final paragraphs = [
        for (final text
            in find
                .descendant(
                  of: find.byType(Pager),
                  matching: find.byType(RichText),
                )
                .evaluate())
          text.renderObject! as RenderParagraph,
      ];
      var end = pager.left;
      for (final paragraph in paragraphs) {
        final text = paragraph.text.toPlainText();
        final rect = paragraph.localToGlobal(Offset.zero) & paragraph.size;
        expect(
          paragraph.getMaxIntrinsicWidth(double.infinity),
          lessThanOrEqualTo(paragraph.size.width + 0.01),
          reason: "$why: $text is cut",
        );
        expect(rect.left, greaterThanOrEqualTo(end - 0.01), reason: why);
        end = rect.right;
      }
      expect(end, lessThanOrEqualTo(pager.right), reason: why);

      // Each number's cell holds its digits with 8 each side; but page 97's
      // numbers need 5.7 more than the room, so on that page alone the room
      // beside their digits narrows, to just over 7.
      Finder shown(String text) =>
          find.descendant(of: find.byType(Pager), matching: find.text(text));
      for (final paragraph in paragraphs) {
        final text = paragraph.text.toPlainText();
        if (int.tryParse(text) == null) continue;
        final cell = find
            .ancestor(
              of: shown(text),
              matching: find.byWidgetPredicate(
                (w) => w is SizedBox && w.width != null && w.height == 44,
              ),
            )
            .first;
        expect(
          tester.renderObject<RenderBox>(cell).size.width,
          greaterThanOrEqualTo(
            paragraph.size.width + 2 * (page == 97 ? 7 : 8) - 0.01,
          ),
          reason: "$why: $text's cell",
        );
      }

      // The page shown's box is 36 square.
      final current = find.ancestor(
        of: shown("$page"),
        matching: find.byType(TextButton),
      );
      expect(
        tester.getSize(
          find.descendant(of: current, matching: find.byType(Material)),
        ),
        const Size(36, 36),
        reason: why,
      );

      // Nor do the numbers shrink whole.
      final fitted = tester.renderObject<RenderFittedBox>(
        find.byType(FittedBox),
      );
      expect(fitted.size.width, fitted.child!.size.width, reason: why);
    }
  });
}
