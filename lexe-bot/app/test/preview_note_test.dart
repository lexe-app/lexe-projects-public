// A call's note, as whom it emails, shows whole where it fits on one line of
// its box; where it doesn't, a list shows an entry to a line, indented, and a
// sentence wraps. Apart from the approval's other tests, as the app's font,
// once loaded, stays.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show NoteList, PreviewNote, PreviewSubject, PreviewView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts, Space;
import 'package:lexe_bot/widget/components.dart' show Balanced;
import 'package:lexe_bot/widget/payment.dart' show Callout;

import 'approval_test.dart' show pumpCard;

const NoteList list = NoteList(
  lead: "Emails the 8 guests:",
  items: ["a@x.example", "b@x.example", "c@x.example", "and 5 more"],
);
const PreviewNote lists = PreviewNote(
  text: "Emails the 8 guests: a@x.example, b@x.example, c@x.example and 5 more",
  list: list,
);
const PreviewNote sentence = PreviewNote(
  text: "Emails your answer to the organizer, a.long.address@mail.example.com",
);

/// The height of a line of a note.
const double line = Fonts.size200 * 1.4;

/// The card of a call with `note`, `width` wide.
Future<void> pumpNote(
  WidgetTester tester,
  PreviewNote note, {
  required double width,
}) => pumpCard(
  tester,
  preview: PreviewView(
    subject: PreviewSubject.other,
    name: "“Sync”",
    rows: const [],
    notes: [note],
  ),
  width: width,
);

/// The note's texts, from the top.
List<String> texts(WidgetTester tester) => [
  for (final text in tester.widgetList<Text>(
    find.descendant(of: find.byType(Callout), matching: find.byType(Text)),
  ))
    text.data!,
];

void main() {
  setUpAll(() async {
    // The test font's letters are each a square, wider than the app's.
    final inter = FontLoader(Fonts.inter)
      ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
    await inter.load();
  });

  testWidgets("shows whole where it fits on one line", (tester) async {
    await pumpNote(tester, lists, width: 800);
    expect(texts(tester), [lists.text]);
    final height = tester.getSize(find.text(lists.text)).height;
    expect(height, moreOrLessEquals(line, epsilon: 1));
  });

  testWidgets("shows its list an entry to a line where it doesn't fit", (
    tester,
  ) async {
    await pumpNote(tester, lists, width: 390);
    expect(tester.takeException(), isNull);
    expect(texts(tester), [list.lead, ...list.items]);

    // Each under the one before, a step in from what leads them.
    final lead = tester.getTopLeft(find.text(list.lead));
    for (final (i, item) in list.items.indexed) {
      final at = tester.getTopLeft(find.text(item));
      expect(at.dx, lead.dx + Space.s400);
      expect(at.dy, moreOrLessEquals(lead.dy + line * (i + 1), epsilon: 3));
    }

    // Read out once, in order.
    final semantics = tester.ensureSemantics();
    final said = [list.lead, ...list.items].join("\n");
    expect(find.bySemanticsLabel(said), findsOne);
    semantics.dispose();
  });

  testWidgets("turns into a list just where it would wrap", (tester) async {
    var (whole, listed) = (0, 0);
    for (var width = 660.0; width > 480; width -= 1) {
      await pumpNote(tester, lists, width: width);
      if (texts(tester).length == 1) {
        // Once a list, it stays one as its box narrows.
        expect(listed, 0);
        final height = tester.getSize(find.text(lists.text)).height;
        expect(height, moreOrLessEquals(line, epsilon: 1));
        whole++;
        continue;
      }
      // At the first width that it doesn't fit, the whole would wrap.
      if (listed++ == 0) {
        await pumpNote(tester, PreviewNote(text: lists.text), width: width);
        final height = tester.getSize(find.text(lists.text)).height;
        expect(height, greaterThan(line * 1.5));
      }
    }
    expect(whole, greaterThan(0));
    expect(listed, greaterThan(0));
  });

  testWidgets("wraps as a sentence where it lists nothing", (tester) async {
    await pumpNote(tester, sentence, width: 390);
    expect(texts(tester), [sentence.text]);
    final shown = find.text(sentence.text);
    expect(tester.getSize(shown).height, greaterThan(line * 1.5));
    expect(find.ancestor(of: shown, matching: find.byType(Balanced)), findsOne);
  });
}
