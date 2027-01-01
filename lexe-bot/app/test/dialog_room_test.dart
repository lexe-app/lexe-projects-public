// The room a dialog's actions leave its fields above a keyboard, in the app's
// font. These tests live apart from the others because the font stays loaded.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/widget/components.dart' show WordedField;

import 'address_text_test.dart' show largest;
import 'dialog_words_test.dart'
    show Screen, dialog, fields, middling, show, small, tall, type;

/// A small phone whose keyboard leaves `room` points under its safe area.
Screen leaving(double room) => (
  size: small.size,
  top: small.top,
  bottom: small.bottom,
  keyboard: small.size.height - small.top - room,
);

final scroller = find.descendant(
  of: dialog,
  matching: find.byType(SingleChildScrollView),
);

/// Checks that `part` is whole within the dialog's scrolled view.
void inView(WidgetTester tester, Finder part, String reason) {
  final view = tester.getRect(scroller.first).inflate(0.1);
  final at = tester.getRect(part);
  expect(view.top, lessThanOrEqualTo(at.top), reason: "$reason, top");
  expect(view.bottom, greaterThanOrEqualTo(at.bottom), reason: reason);
}

/// Scrolls the dialog to its start, or its end.
Future<void> scrollTo(WidgetTester tester, {required bool end}) async {
  final position = tester
      .state<ScrollableState>(
        find
            .descendant(of: scroller.first, matching: find.byType(Scrollable))
            .first,
      )
      .position;
  position.jumpTo(end ? position.maxScrollExtent : 0);
  await tester.pumpAndSettle();
}

void main() {
  final onPhone = TargetPlatformVariant.only(TargetPlatform.iOS);

  for (final room in [270.0, 280.0, 288.0, 290.0, 320.0]) {
    for (final scale in [middling, largest]) {
      for (final (i, name) in ["message", "name", "time zone"].indexed) {
        testWidgets(
          "a new routine shows its $name field whole with its label in "
          "${room.round()} points at $scale×",
          (tester) async {
            await show(tester, "new routine", leaving(room), scale);
            // Alone, its example can take more than the room at this size.
            if (i == 0) await tester.enterText(fields.at(i), "Hi");
            await type(tester, i, leaving(room));
            expect(tester.takeException(), isNull);
            inView(
              tester,
              find.ancestor(
                of: fields.at(i),
                matching: find.byType(WordedField),
              ),
              name,
            );

            await scrollTo(tester, end: true);
            for (final action in ["Cancel", "Add routine"]) {
              expect(find.text(action).hitTestable(), findsOne);
            }
          },
          variant: onPhone,
        );
      }
    }
  }

  testWidgets("a dialog's actions stay under its content where they leave it "
      "room for a field", (tester) async {
    for (final (name, screen, scale) in [
      ("new routine", tall, 1.0),
      ("new routine", tall, largest),
      ("delete account", small, 1.0),
    ]) {
      await show(tester, name, screen, scale);
      expect(
        find.descendant(of: scroller.first, matching: find.text("Cancel")),
        findsNothing,
        reason: "$name at $scale",
      );
      await tester.pumpWidget(const SizedBox());
    }
  }, variant: onPhone);
}
