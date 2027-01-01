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

double buttonPadding(WidgetTester tester, Finder button, String label) {
  final bounds = tester.getRect(button);
  final words = tester.getRect(
    find.descendant(of: button, matching: find.text(label)),
  );
  expect(bounds.height, greaterThanOrEqualTo(44));
  expect(words.top - bounds.top, closeTo(bounds.bottom - words.bottom, 0.1));
  return words.top - bounds.top;
}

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
      await tester.pumpAndSettle();
      final actions = [
        (find.widgetWithText(TextButton, "Cancel"), "Cancel"),
        (find.widgetWithText(FilledButton, "Rename"), "Rename"),
      ];
      final standard = [
        for (final (button, label) in actions)
          buttonPadding(tester, button, label),
      ];
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();

      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      await tester.pumpAndSettle();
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
      final scroll = find.descendant(
        of: dialog,
        matching: find.byType(SingleChildScrollView),
      );
      void expectVisible() {
        final viewport = tester.getRect(scroll);
        final heading = tester.getRect(find.text("Rename chat"));
        expect(heading.top, greaterThanOrEqualTo(viewport.top));
        expect(heading.bottom, lessThanOrEqualTo(viewport.bottom));
        for (final caret in [start, end]) {
          expect(
            editable.localToGlobal(caret.topLeft).dy,
            greaterThanOrEqualTo(viewport.top),
          );
          expect(
            editable.localToGlobal(caret.bottomLeft).dy,
            lessThanOrEqualTo(viewport.bottom),
          );
          expect(editable.paintBounds.contains(caret.center), isTrue);
        }
      }

      expectVisible();
      expect(end.top, greaterThan(start.top));
      tester.state<EditableTextState>(field).widget.controller.selection =
          const TextSelection.collapsed(offset: 13);
      await tester.pumpAndSettle();
      expectVisible();
      for (final (i, (button, label)) in actions.indexed) {
        expect(buttonPadding(tester, button, label), closeTo(standard[i], 0.1));
      }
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

  testWidgets(
    "New chat keeps its padding at the largest text",
    (tester) async {
      await phone(tester);
      final t = TestStore()..signIn();
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pumpAndSettle();
      final button = find.widgetWithText(FilledButton, "New chat");
      final standard = buttonPadding(tester, button, "New chat");
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpAndSettle();
      expect(buttonPadding(tester, button, "New chat"), closeTo(standard, 0.1));
    },
    variant: const TargetPlatformVariant({TargetPlatform.iOS}),
  );
}
