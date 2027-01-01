// An approval's heading on a phone, in the app's font. These tests live apart
// from the others because the font stays loaded.

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/widget/blocks.dart' show ApprovalCard;

import 'address_text_test.dart' show largest;
import 'approval_test.dart' show pumpCard;
import 'connection_words_test.dart' show splitWords;
import 'phone_width_test.dart' show phone;

const short = "cargo test --workspace";
const long =
    "cargo test --workspace --all-targets --locked --offline -- "
    "--nocapture --test-threads 1 an_approval_shows_its_command";

/// The paragraph of the heading that shows `text`, and where in it.
(RenderParagraph, int) headingOf(WidgetTester tester, String text) {
  final shown = tester
      .renderObjectList<RenderParagraph>(
        find.descendant(
          of: find.byType(ApprovalCard),
          matching: find.byType(RichText),
        ),
      )
      .firstWhere((shown) => shown.text.toPlainText().contains(text));
  return (shown, shown.text.toPlainText().indexOf(text));
}

/// How wide `word` shows in the heading, and how wide it is whole.
(double, double) widthsOf(WidgetTester tester, String word) {
  final (shown, at) = headingOf(tester, word);
  double width(List<TextBox> boxes) =>
      boxes.fold(0, (sum, box) => sum + box.right - box.left);
  final range = TextSelection(baseOffset: at, extentOffset: at + word.length);
  final whole = TextPainter(
    text: shown.text,
    textDirection: TextDirection.ltr,
    textScaler: shown.textScaler,
  )..layout();
  addTearDown(whole.dispose);
  return (
    width(shown.getBoxesForSelection(range)),
    width(whole.getBoxesForSelection(range)),
  );
}

void main() {
  for (final width in [320.0, 390.0]) {
    for (final scale in [1.0, largest]) {
      for (final (name, command) in [("short", short), ("long", long)]) {
        testWidgets("the heading shows a $name command from its first word, "
            "${width.round()} points wide at $scale×", (tester) async {
          await phone(tester);
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          await pumpCard(tester, width: width, height: 1600, detail: command);
          expect(tester.takeException(), isNull);

          for (final word in ["Allow:", "Running", "cargo"]) {
            final (shown, whole) = widthsOf(tester, word);
            expect(shown, closeTo(whole, 1), reason: word);
          }
          final (shown, at) = headingOf(tester, "cargo");
          expect(shown.maxLines, 2);
          expect(shown.overflow, TextOverflow.ellipsis);
          // Apart from the question, the command starts a line of its own.
          final apart = scale == largest;
          expect(at, apart ? 0 : greaterThan(0));
          expect(splitWords(tester, find.byType(ApprovalCard)), isEmpty);
        });
      }

      testWidgets("a screen reader reads the question and its command as one, "
          "${width.round()} points wide at $scale×", (tester) async {
        final semantics = tester.ensureSemantics();
        await phone(tester);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await pumpCard(tester, width: width, height: 1600, detail: long);
        expect(
          find.bySemanticsLabel(
            RegExp("^Allow: Running\\s+${RegExp.escape(long)}\$"),
          ),
          findsOne,
        );
        semantics.dispose();
      });
    }
  }

  for (final (width, command, place) in const [
    (320.0, short, Rect.fromLTRB(39.5, 13.5, 306.5, 50.5)),
    (390.0, short, Rect.fromLTRB(39.5, 13.5, 376.5, 32.5)),
    (390.0, long, Rect.fromLTRB(39.5, 13.5, 376.5, 50.5)),
    (800.0, short, Rect.fromLTRB(39.5, 13.5, 786.5, 32.5)),
  ]) {
    testWidgets("at standard text the heading stays where it was, "
        "${width.round()} points wide, $command", (tester) async {
      await phone(tester);
      await pumpCard(tester, width: width, detail: command);
      final (shown, _) = headingOf(tester, "cargo");
      final at = shown.localToGlobal(Offset.zero) & shown.size;
      expect(at, rectMoreOrLessEquals(place, epsilon: 0.1));
    });
  }
}
