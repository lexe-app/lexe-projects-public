import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatUpdate,
        ChatView,
        EditIntent,
        RoutineRef,
        RunView,
        UserBlockContent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show EditMessage;

import 'fixtures.dart';

const tooLong = "Too long: a message can carry 100,000 characters at most.";

/// Chat `a`, its message "Hi" being edited.
Future<TestStore> pumpEdit(WidgetTester tester) async {
  final t = TestStore()..signIn();
  t.openChat([userBlock("1", "Hi")]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  await tester.longPress(find.text("Hi"));
  await tester.pumpAndSettle();
  await tester.tap(find.text("Edit message"));
  await tester.pumpAndSettle();
  return t;
}

/// The actions in the menu a long press shows, in order.
List<String> menu(WidgetTester tester) => [
  for (final tile in tester.widgetList<ListTile>(find.byType(ListTile)))
    (tile.title! as Text).data!,
];

final field = find.descendant(
  of: find.byType(EditMessage),
  matching: find.byType(TextField),
);
final send = find.descendant(
  of: find.byType(EditMessage),
  matching: find.widgetWithText(FilledButton, "Send"),
);

String text(WidgetTester tester) =>
    tester.widget<TextField>(field).controller!.text;

bool canSend(WidgetTester tester) =>
    tester.widget<FilledButton>(send).onPressed != null;

Iterable<EditIntent> edits(TestStore t) => t.dispatched.whereType();

/// Chat `a`, its turn running.
const ChatView thinking = ChatView(
  id: "a",
  home: "cloud",
  title: "Look at my notes",
  run: RunView.thinking,
  modelQuiet: false,
  pending: false,
  held: true,
  browser: false,
);

void main() {
  testWidgets("a message's actions are the web's, in its order, and a fork "
      "and a report are a reply's alone", (tester) async {
    final t = TestStore()..signIn();
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    final lefts = [
      for (final label in [
        "Copy reply",
        "Regenerate reply",
        "Fork chat from here",
        "Report reply",
      ])
        tester.getTopLeft(find.byTooltip(label)).dx,
    ];
    expect(lefts, [...lefts]..sort());

    await tester.longPress(find.text("Hi"));
    await tester.pumpAndSettle();
    expect(menu(tester), [
      "Copy message",
      "Edit message",
      "Rewind to before this message",
    ]);
  });

  group("while a turn runs", () {
    testWidgets("an open edit can't send, and keeps its text", (tester) async {
      final t = await pumpEdit(tester);
      await tester.enterText(field, "Hello");
      t.apply(const ChatUpdate(chat: thinking));
      await tester.pump();
      expect(canSend(tester), isFalse);
      expect(text(tester), "Hello");

      t.apply(const ChatUpdate(chat: chatView));
      await tester.pump();
      expect(canSend(tester), isTrue);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(edits(t), [EditIntent(chat: "a", node: "node-1", text: "Hello")]);
    });

    testWidgets("no message offers an edit, a rewind or a regeneration", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
      t.apply(const ChatUpdate(chat: thinking));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: t.store)),
        ),
      );
      expect(find.byTooltip("Regenerate reply"), findsNothing);
      expect(find.byTooltip("Fork chat from here"), findsOne);
      // The header's status may animate, which never settles.
      await tester.longPress(find.text("Hi"));
      await tester.pump(const Duration(seconds: 1));
      expect(menu(tester), ["Copy message"]);
    });
  });

  testWidgets("a message a routine's run sent names it, and can't be edited", (
    tester,
  ) async {
    /// `text`, which a run of the routine `name` sent, as block `key`.
    Block run(String key, String text, String? name) => Block(
      key: key,
      at: 1,
      content: UserBlockContent(
        node: "node-$key",
        text: text,
        attachments: const [],
        mine: false,
        routine: RoutineRef(id: "r$key", name: name),
      ),
    );
    final t = TestStore()..signIn();
    t.openChat([
      run("1", "Water the plants", "Plants"),
      replyBlock("2", "Done"),
      run("3", "Feed the cat", null),
    ]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    expect(find.text("Routine: Plants"), findsOneWidget);
    expect(find.text("Routine"), findsOneWidget);
    await tester.longPress(find.text("Water the plants"));
    await tester.pumpAndSettle();
    expect(menu(tester), ["Copy message"]);
  });

  group("an edit past the message cap", () {
    testWidgets("stays open with its text, sending nothing, until under it", (
      tester,
    ) async {
      final t = await pumpEdit(tester);
      final long = "a" * 100001;
      await tester.enterText(field, long);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(text(tester), long);
      expect(edits(t), isEmpty);
      expect(canSend(tester), isFalse);
      expect(find.text(tooLong), findsOne);

      final most = "a" * 100000;
      await tester.enterText(field, most);
      await tester.pump();
      expect(canSend(tester), isTrue);
      expect(find.text(tooLong), findsNothing);
      await tester.tap(send);
      await tester.pumpAndSettle();
      expect(find.byType(EditMessage), findsNothing);
      expect(edits(t), [EditIntent(chat: "a", node: "node-1", text: most)]);
    });

    testWidgets("keeps out a paste past it, saying why", (tester) async {
      await pumpEdit(tester);
      await tester.showKeyboard(field);

      /// Pastes `pasted` at the end of `before`, as a phone's keyboard does.
      Future<void> paste(String before, String pasted) async {
        final after = "$before$pasted";
        tester.testTextInput.updateEditingValue(
          TextEditingValue(
            text: after,
            selection: TextSelection.collapsed(offset: after.length),
          ),
        );
        await tester.pump();
      }

      await paste("Hi", "a" * 99999);
      expect(text(tester), "Hi");
      expect(find.text(tooLong), findsOne);
      expect(canSend(tester), isTrue);

      // Until the text changes.
      await tester.enterText(field, "Hi there");
      await tester.pump();
      expect(find.text(tooLong), findsNothing);

      // Under it, a paste goes in.
      await paste("Hi there", "a" * 99992);
      expect(text(tester), "Hi there${"a" * 99992}");
      expect(find.text(tooLong), findsNothing);
    });
  });
}
