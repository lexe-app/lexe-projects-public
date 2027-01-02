import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatUpdate,
        ChatView,
        EditIntent,
        EffectBlockContent,
        RewindIntent,
        RoutineRef,
        RunView,
        SendIntent,
        UserBlockContent;
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart'
    show EditMessage, StreamingDot, UserMessage;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'fake.dart' show drawUntil, startFake, until, untilShown;
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;

const tooLong =
    "This message is too long. A message can have at most 100,000 characters.";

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

/// Chat `a`: the message "Hi", and the reply "Hello".
Future<TestStore> pumpChat(WidgetTester tester) async {
  final t = TestStore()..signIn();
  t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  return t;
}

/// Whether the buttons with `tooltips` are left to right in a row.
bool inOrder(WidgetTester tester, List<String> tooltips) {
  final lefts = [
    for (final tooltip in tooltips)
      tester.getTopLeft(find.byTooltip(tooltip)).dx,
  ];
  return listEquals(lefts, [...lefts]..sort());
}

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
    await pumpChat(tester);
    final row = ["Copy reply", "Regenerate reply", "More for this reply"];
    expect(inOrder(tester, row), isTrue);
    await tester.tap(find.byTooltip("More for this reply"));
    await tester.pumpAndSettle();
    expect(find.text("New chat from here"), findsOne);
    expect(find.text("Report reply"), findsOne);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    // A phone's long press offers them all.
    await tester.longPress(find.text("Hi"));
    await tester.pumpAndSettle();
    expect(menu(tester), [
      "Copy message",
      "Edit message",
      "Go back to before this message",
    ]);
  });

  testWidgets(
    "a desktop's message offers Copy and Edit, and Go back in a menu",
    (tester) async {
      final t = await pumpChat(tester);
      final row = ["Copy message", "Edit message", "More for this message"];
      expect(inOrder(tester, row), isTrue);
      expect(find.byTooltip("Go back to before this message"), findsNothing);

      // The row shows on hover.
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(find.text("Hi")));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byTooltip("More for this message"),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text("Go back to before this message"));
      await tester.pumpAndSettle();
      expect(t.dispatched.whereType<RewindIntent>(), [
        const RewindIntent(chat: "a", node: "node-1"),
      ]);
      await mouse.removePointer();
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  // The home stops the turn before each, so each goes at once.
  group("while a turn runs", () {
    testWidgets("an open edit sends", (tester) async {
      final t = await pumpEdit(tester);
      await tester.enterText(field, "Hello");
      t.apply(const ChatUpdate(chat: thinking));
      await tester.pump();
      expect(canSend(tester), isTrue);
      await tester.tap(send);
      // The header's status may animate, which never settles.
      await tester.pump(const Duration(seconds: 1));
      expect(edits(t), [EditIntent(chat: "a", node: "node-1", text: "Hello")]);
    });

    testWidgets("a message still offers an edit, a rewind and a regeneration", (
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
      expect(find.byTooltip("Regenerate reply"), findsOne);
      expect(find.byTooltip("More for this reply"), findsOne);
      // The header's status may animate, which never settles.
      await tester.longPress(find.text("Hi"));
      await tester.pump(const Duration(seconds: 1));
      expect(menu(tester), [
        "Copy message",
        "Edit message",
        "Go back to before this message",
      ]);
    });

    testWidgets("an edit stops the answer, then goes, on the fake", (
      tester,
    ) async {
      final store = (await tester.runAsync(() async {
        final store = startFake("signed_in");
        await until(() => store.chats.value.isNotEmpty);
        return store;
      }))!;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: store)),
        ),
      );

      // The fake's agent writes a long reply to a message with "long" in it.
      // The chat's title is the message too.
      const asked = "Tell me something long";
      Finder message(String text) => find.descendant(
        of: find.byType(UserMessage),
        matching: find.text(text),
      );
      store.dispatch(const SendIntent(text: asked));
      await untilShown(tester, find.byType(StreamingDot));
      await tester.longPress(message(asked));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text("Edit message"));
      await tester.pump(const Duration(seconds: 1));
      await tester.enterText(field, "Read this quickly");
      await tester.pump();
      expect(canSend(tester), isTrue);
      await tester.tap(send);

      // The edit is a second version, which the agent answers.
      await untilShown(tester, message("Read this quickly"));
      await drawUntil(
        tester,
        () => store.chat.value?.run == RunView.idle,
        what: "the edit's answer",
      );
      expect(message(asked), findsNothing);
      expect(find.text("2 / 2"), findsOne);
      expect(find.text("Stopped"), findsNothing);

      // The first version's answer was stopped.
      await tester.tap(find.byTooltip("Previous version"));
      await untilShown(tester, find.text("Stopped"));
    });
  });

  testWidgets("a message a routine's run sent names it, and is edited and "
      "rewound as a person's", (tester) async {
    /// `text`, which a run of the routine `name` sent, as block `key`.
    Block run(String key, String text, String? name) => Block(
      key: key,
      at: 1,
      content: UserBlockContent(
        node: "node-$key",
        text: text,
        shown: const [],
        attachments: const [],
        mine: false,
        continues: false,
        routine: RoutineRef(id: "r$key", name: name),
      ),
    );
    const emailed = "Sent an email to sam@example.com";
    final t = TestStore()..signIn();
    t.openChat([
      run("1", "Water the plants", "Plants"),
      const Block(
        key: "e",
        at: 2,
        content: EffectBlockContent(node: "n-e", what: emailed, detail: "{}"),
      ),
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
    expect(menu(tester), [
      "Copy message",
      "Edit message",
      "Go back to before this message",
    ]);

    // Its edit opens with its text.
    await tester.tap(find.text("Edit message"));
    await tester.pumpAndSettle();
    expect(text(tester), "Water the plants");
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();

    // Its rewind asks first, past what the agent did after it.
    await tester.longPress(find.text("Water the plants"));
    await tester.pumpAndSettle();
    await tester.tap(find.text("Go back to before this message"));
    await tester.pumpAndSettle();
    final dialog = find.byType(AlertDialog);
    expect(find.text("Go back anyway?"), findsOne);
    expect(find.descendant(of: dialog, matching: find.text(emailed)), findsOne);
    expect(t.dispatched.whereType<RewindIntent>(), isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, "Go back"));
    await tester.pumpAndSettle();
    expect(t.dispatched.whereType<RewindIntent>(), [
      const RewindIntent(chat: "a", node: "node-1"),
    ]);
  });

  for (final scale in [1.0, 3.12]) {
    testWidgets("a small phone's keyboard leaves an edit in view, text scale "
        "$scale", (tester) async {
      await phone(tester, size: const Size(320, 568));
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await pumpEdit(tester);
      final composer = find.byType(Composer).hitTestable();
      expect(composer, findsOne);

      tester.view.viewInsets = const FakeViewPadding(bottom: 260);
      await tester.pumpAndSettle();
      // In the largest text, a person scrolls to the edit's buttons.
      final shown = tester.getRect(
        scale == 1 ? find.byType(EditMessage) : field,
      );
      final header = tester.getRect(find.byType(ChatHeader));
      expect(shown.top, greaterThanOrEqualTo(header.bottom));
      expect(shown.bottom, lessThanOrEqualTo(568 - 260));
      expect(composer, findsNothing);

      // The composer comes back with the room.
      tester.view.viewInsets = FakeViewPadding.zero;
      await tester.pumpAndSettle();
      expect(composer, findsOne);
      expect(tester.takeException(), isNull);
    });
  }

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
