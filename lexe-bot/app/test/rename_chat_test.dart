// Renaming a chat by the pencil beside its title, which takes Rename's place
// in the chat's menu.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChatUpdate, ChatView, RenameIntent, RunView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;

import 'fixtures.dart';
import 'phone_width_test.dart' show phone;
import 'privacy_composer_test.dart' show showChat;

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

  testWidgets(
    "the whole title starts in view at the largest text",
    (tester) async {
      const size = Size(402, 874);
      await phone(tester, size: size);
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      t.openChat(const []);
      t.apply(
        const ChatUpdate(
          chat: ChatView(
            id: "a",
            home: "cloud",
            title: "A garden plan",
            run: RunView.idle,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
        ),
      );
      await showChat(tester, t.store, size);
      await tester.tap(find.byTooltip("Rename chat"));
      tester.view.viewInsets = FakeViewPadding(
        bottom: 318 * tester.view.devicePixelRatio,
      );
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpAndSettle();

      final dialog = find.byType(AlertDialog);
      final field = find.descendant(
        of: dialog,
        matching: find.byType(EditableText),
      );
      final editable = tester.state<EditableTextState>(field).renderEditable;
      final start = editable.getLocalRectForCaret(
        const TextPosition(offset: 0),
      );
      final end = editable.getLocalRectForCaret(const TextPosition(offset: 13));
      expect(editable.paintBounds.contains(start.center), isTrue);
      expect(editable.paintBounds.contains(end.center), isTrue);
      expect(end.top, greaterThan(start.top));
      await tester.enterText(field, "Garden notes");
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(
        t.dispatched.last,
        RenameIntent(chat: chatView.id, title: "Garden notes"),
      );
      expect(tester.takeException(), isNull);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );
}
