// Renaming a chat by the pencil beside its title, which takes Rename's place
// in the chat's menu.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show RenameIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;

import 'fixtures.dart';

void main() {
  testWidgets("the pencil beside the title renames the chat", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    await tester.pumpWidget(LexeBotApp(store: t.store));
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();

    // The chat's menu has no Rename of its own.
    await tester.tap(find.byTooltip("Chat actions"));
    await tester.pumpAndSettle();
    expect(find.text("Delete"), findsOne);
    expect(find.text("Rename"), findsNothing);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip("Rename chat"));
    await tester.pumpAndSettle();
    expect(find.text("Rename chat"), findsOne);
    final field = find.descendant(
      of: find.byType(AlertDialog),
      matching: find.byType(TextField),
    );
    expect(tester.widget<TextField>(field).controller?.text, chatView.title);

    await tester.enterText(field, "Notes, looked at");
    await tester.tap(find.widgetWithText(FilledButton, "Rename"));
    await tester.pumpAndSettle();
    expect(
      t.dispatched.last,
      RenameIntent(chat: chatView.id, title: "Notes, looked at"),
    );
  });
}
