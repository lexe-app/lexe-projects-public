// Asking to be sure of an act that can't be undone.

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show confirmForGood;

void main() {
  testWidgets("Cancel is focused, so Enter takes it, and the act's button "
      "confirms", (tester) async {
    final answers = <bool>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => answers.add(
              await confirmForGood(
                context,
                title: "Delete chat?",
                body: "It disappears from your devices.",
                action: "Delete",
              ),
            ),
            child: const Text("Ask"),
          ),
        ),
      ),
    );
    Future<void> ask() async {
      await tester.tap(find.text("Ask"));
      await tester.pumpAndSettle();
    }

    await ask();
    expect(Focus.of(tester.element(find.text("Cancel"))).hasPrimaryFocus, true);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(answers, [false]);

    await ask();
    await tester.tap(find.widgetWithText(FilledButton, "Delete"));
    await tester.pumpAndSettle();
    expect(answers, [false, true]);
  });
}
