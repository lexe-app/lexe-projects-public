// Renaming a chat by the pencil beside its title, which takes Rename's place
// in the chat's menu.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Intent, RenameIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/chats.dart' show renameChat;

import 'fixtures.dart';
import 'phone_width_test.dart' show phone;

double buttonPadding(WidgetTester tester, Finder button, String label) {
  final bounds = tester.getRect(button);
  final words = tester.getRect(
    find.descendant(of: button, matching: find.text(label)),
  );
  expect(bounds.height, greaterThanOrEqualTo(44));
  expect(words.top - bounds.top, closeTo(bounds.bottom - words.bottom, 0.1));
  return words.top - bounds.top;
}

void expectContained(Rect inner, Rect outer) {
  expect(
    outer.intersect(inner),
    inner,
    reason: "$inner must fit within $outer",
  );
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

  const phoneSize = Size(402, 874);
  const smallPhoneSize = Size(320, 568);
  for (final (size, top, keyboard) in [
    (phoneSize, 62.0, 318.0),
    (phoneSize, 62.0, 336.0),
    (phoneSize, 62.0, 346.0),
    (smallPhoneSize, 0.0, 346.0),
  ]) {
    final shortScreen = size == smallPhoneSize;
    final visible = shortScreen ? "buttons" : "heading, title, and buttons";
    testWidgets(
      "Rename chat keeps its $visible in view at the largest text "
      "(${size.width.toInt()}x${size.height.toInt()}, "
      "${keyboard.toInt()}-point keyboard)",
      (tester) async {
        const title = "A garden plan";
        await phone(tester, size: size);
        tester.view.viewPadding = tester.view.padding = FakeViewPadding(
          top: top,
        );
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final dispatched = <Intent>[];
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () =>
                      renameChat(context, dispatched.add, chatView.id, title),
                  child: const Text("Open"),
                ),
              ),
            ),
          ),
        );

        Future<void> open() async {
          await tester.tap(find.text("Open"));
          await tester.pumpAndSettle();
        }

        await open();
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
        await open();
        tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
        await tester.pumpAndSettle();

        final dialog = find.byType(AlertDialog);
        final heading = find.text("Rename chat");
        final field = find.byType(TextField);
        final edit = tester.state<EditableTextState>(find.byType(EditableText));
        final editable = edit.renderEditable;
        final controller = edit.widget.controller;
        final scroll = find.descendant(
          of: dialog,
          matching: find.byType(SingleChildScrollView),
        );
        final available = Rect.fromLTRB(
          0,
          top,
          size.width,
          size.height - keyboard,
        );

        void expectActionsVisible() {
          for (final (i, (button, label)) in actions.indexed) {
            expectContained(tester.getRect(button), available);
            expect(button.hitTestable(), findsOne);
            expect(
              buttonPadding(tester, button, label),
              closeTo(standard[i], 0.1),
            );
          }
        }

        if (shortScreen) {
          final outerScroll = tester
              .state<ScrollableState>(
                find
                    .descendant(of: scroll, matching: find.byType(Scrollable))
                    .first,
              )
              .position;
          expect(outerScroll.maxScrollExtent, greaterThan(0));
          outerScroll.jumpTo(0);
          await tester.pumpAndSettle();
          expect(
            tester.getRect(heading).top,
            greaterThanOrEqualTo(tester.getRect(scroll).top),
          );
          expectActionsVisible();
          outerScroll.jumpTo(outerScroll.maxScrollExtent);
          await tester.pumpAndSettle();
          expect(
            tester.getRect(heading).top,
            lessThan(tester.getRect(scroll).top),
          );
          expectActionsVisible();
          return;
        }

        expect(find.bySemanticsLabel("Rename chat"), findsOne);
        for (final offset in [0, title.length]) {
          tester.testTextInput.updateEditingValue(
            controller.value.copyWith(
              selection: TextSelection.collapsed(offset: offset),
            ),
          );
          await tester.pumpAndSettle();
          final viewport = tester.getRect(scroll);
          expectContained(tester.getRect(heading), viewport);
          expectContained(tester.getRect(field), viewport);
          final lines = editable.getBoxesForSelection(
            TextSelection(baseOffset: 0, extentOffset: title.length),
          );
          expect(lines, hasLength(2));
          for (final line in lines) {
            expectContained(line.toRect(), editable.paintBounds);
          }
          expect(controller.selection, TextSelection.collapsed(offset: offset));
          final caret = editable.getLocalRectForCaret(
            controller.selection.extent,
          );
          expectContained(
            editable.localToGlobal(caret.topLeft) & caret.size,
            tester.getRect(field),
          );
          expectActionsVisible();
        }

        const longer = "A garden plan for spring";
        await tester.enterText(field, longer);
        await tester.pumpAndSettle();
        final lines = editable.getBoxesForSelection(
          TextSelection(baseOffset: 0, extentOffset: longer.length),
        );
        // A visual line can have multiple selection boxes.
        expect(lines.map((box) => box.top).toSet(), hasLength(3));
        expect(lines.first.top, lessThan(editable.paintBounds.top));
        expectContained(lines.last.toRect(), editable.paintBounds);
        expectContained(tester.getRect(heading), tester.getRect(scroll));
        expectContained(tester.getRect(field), tester.getRect(scroll));
        expectActionsVisible();

        await tester.testTextInput.receiveAction(TextInputAction.done);
        await tester.pumpAndSettle();
        expect(
          dispatched.single,
          RenameIntent(chat: chatView.id, title: longer),
        );
        expect(tester.takeException(), isNull);
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );
  }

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
