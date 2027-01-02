// A chat's export, from the chat's menu and its row's, which offer it once
// the device holds the chat: the dialog that asks what the file holds
// besides the messages, which exports nothing once closed without "Export";
// the name the saver is offered and the bytes it is given, kept where the
// user chose on a desktop or handed over on a phone; a save dialog closed
// with no place, which shows nothing; and a failure, which shows. The chat's
// menu also starts a new chat on the chat's home.

import 'dart:convert' show utf8;
import 'dart:io' show File, FileSystemException;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show ChatExport, FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ErrorKind,
        ErrorView,
        ExportParts,
        ForkIntent,
        OpenChatIntent,
        RunView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;

import 'fake.dart' show TestSaver, drawUntil;
import 'fixtures.dart';

const String title = "Look at my notes";
const String name = "$title.md";

/// The parts asked for with nothing ticked.
const ExportParts none = ExportParts(
  details: false,
  instructions: false,
  thinking: false,
  tools: false,
);

/// The dialog's rows, in order: each part's name and its line.
const List<(String, String)> rows = [
  ("Thinking", "The agent's reasoning."),
  (
    "Tool use",
    "Each tool the agent used, with its input and result. May hold the "
        "contents of mail and files that the chat read.",
  ),
  (
    "Model's instructions",
    "What the computer gives the model before the chat starts: its "
        "instructions and its tools.",
  ),
  (
    "Technical details",
    "Each step's time and id, each answer's model and token counts, and how "
        "each turn ended.",
  ),
];

final Uint8List markdown = utf8.encode("# $title\n\nExported from lexe.bot.\n");

/// The app in a window `size`, wide by default, signed in with its chat
/// open, saving with `saver`, whose export of chat `a` is [markdown].
Future<TestStore> pumpApp(
  WidgetTester tester,
  TestSaver saver, {
  Size size = const Size(1280, 800),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore(saver: saver)..signIn();
  t.answerExport = (_) async => ChatExport(name: name, data: markdown);
  await tester.pumpWidget(LexeBotApp(store: t.store));
  t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
  await tester.pumpAndSettle();
  return t;
}

/// Opens the chat's menu, in its header.
Future<void> chatMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip("Chat actions"));
  await tester.pumpAndSettle();
}

/// Opens the chat's row's menu, with a long press as on a phone.
Future<void> rowMenu(WidgetTester tester) async {
  await tester.longPress(find.widgetWithText(ChatTile, title));
  await tester.pumpAndSettle();
}

/// The words of the open menu's items.
List<String> items(WidgetTester tester) => [
  for (final item in tester.widgetList<PopupMenuItem<String>>(
    find.byType(PopupMenuItem<String>),
  ))
    (item.child! as Text).data!,
];

/// Chooses Export from the menu that `open` opens, which asks what the
/// file holds.
Future<void> askExport(
  WidgetTester tester,
  Future<void> Function(WidgetTester tester) open,
) async {
  await open(tester);
  expect(items(tester), contains("Export"));
  await tester.tap(find.text("Export"));
  await tester.pumpAndSettle();
}

/// Presses the dialog's "Export".
Future<void> pressExport(WidgetTester tester) async {
  await tester.tap(find.widgetWithText(FilledButton, "Export"));
  await tester.pumpAndSettle();
}

/// Exports from the menu that `open` opens, with nothing ticked.
Future<void> export(
  WidgetTester tester,
  Future<void> Function(WidgetTester tester) open,
) async {
  await askExport(tester, open);
  await pressExport(tester);
}

/// Whether each of the dialog's boxes is ticked, in order.
List<bool?> ticked(WidgetTester tester) => [
  for (final box in tester.widgetList<Checkbox>(find.byType(Checkbox)))
    box.value,
];

/// Whether the dialog that asks what the file holds shows.
bool asking() => find.text("Export chat").evaluate().isNotEmpty;

void main() {
  testWidgets("the chat's menu saves it where the user chose, as on a "
      "desktop", (tester) async {
    final saver = TestSaver();
    final t = await pumpApp(tester, saver);
    await export(tester, chatMenu);
    final file = File("${saver.folder.path}/$name");
    bool saved() => file.existsSync() && file.lengthSync() == markdown.length;
    await drawUntil(tester, saved, what: "the file");
    expect(t.exported, [(chat: "a", parts: none)]);
    expect(saver.suggested, [name]);
    expect(file.readAsBytesSync(), markdown);
    expect(saver.handedOver, isEmpty);
    expect(find.byType(SnackBar), findsNothing);

    // The app closes the file after it is whole, and Windows won't delete
    // it, or its folder as the test ends, while it is open.
    await drawUntil(tester, () {
      try {
        file.deleteSync();
        return true;
      } on FileSystemException {
        return false;
      }
    }, what: "the file closed");
  });

  testWidgets("the row's menu hands it over, as to a phone's share sheet", (
    tester,
  ) async {
    final saver = TestSaver(keeps: false);
    final t = await pumpApp(tester, saver);
    await export(tester, rowMenu);
    await drawUntil(tester, () => saver.handedOver.isNotEmpty);
    expect(t.exported, [(chat: "a", parts: none)]);
    expect(saver.suggested, [name]);
    expect(File(saver.handedOver.single).readAsBytesSync(), markdown);
  });

  testWidgets("one tap opens the chat whose row a long press exported", (
    tester,
  ) async {
    const phone = Size(390, 844);
    final t = await pumpApp(tester, TestSaver(chooses: false), size: phone);
    await export(tester, rowMenu);
    t.dispatched.clear();
    await tester.tap(find.widgetWithText(ChatTile, title));
    await tester.pumpAndSettle();
    expect(t.dispatched, [const OpenChatIntent(chat: "a")]);
  });

  testWidgets("a save dialog closed with no place shows nothing", (
    tester,
  ) async {
    final saver = TestSaver(chooses: false);
    await pumpApp(tester, saver);
    await export(tester, chatMenu);
    await drawUntil(tester, () => saver.suggested.isNotEmpty);
    await tester.pumpAndSettle();
    expect(saver.folder.listSync(), isEmpty);
    expect(find.byType(SnackBar), findsNothing);
  });

  testWidgets("a failure shows why", (tester) async {
    final saver = TestSaver();
    final t = await pumpApp(tester, saver);
    const error = ErrorView(
      kind: ErrorKind.other,
      message: "That chat doesn't exist",
    );
    t.answerExport = (_) async => throw const FailedCallException(error: error);
    await export(tester, rowMenu);
    expect(find.widgetWithText(SnackBar, "That chat doesn't exist"), findsOne);
    expect(saver.suggested, isEmpty);
  });

  testWidgets("both menus ask what the file holds, nothing ticked as it "
      "opens; Cancel, a tap outside, Escape and Back export nothing", (
    tester,
  ) async {
    final t = await pumpApp(tester, TestSaver(chooses: false));
    const unticked = [false, false, false, false];
    await askExport(tester, chatMenu);
    expect(asking(), isTrue);
    final shown = tester
        .widgetList<Text>(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.byType(Text),
          ),
        )
        .map((text) => text.data);
    expect(shown, [
      "Export chat",
      "The file holds your messages and the agent's answers.",
      "Also include",
      for (final (name, line) in rows) ...[name, line],
      "Cancel",
      "Export",
    ]);
    expect(ticked(tester), unticked);
    // A part ticked, then "Cancel".
    await tester.tap(find.text("Tool use"));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, "Cancel"));
    await tester.pumpAndSettle();
    expect(asking(), isFalse);

    await askExport(tester, rowMenu);
    expect(ticked(tester), unticked);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(asking(), isFalse);

    await askExport(tester, chatMenu);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(asking(), isFalse);

    await askExport(tester, chatMenu);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(asking(), isFalse);
    expect(t.exported, isEmpty);
  });

  testWidgets("Export, or Enter, exports exactly the parts ticked, and the "
      "dialog opens again with nothing ticked", (tester) async {
    final t = await pumpApp(tester, TestSaver(chooses: false));
    // Exports with `taps` tapped, once it has checked what they tick.
    Future<void> exportWith(
      List<Finder> taps,
      List<bool> expected, {
      bool enter = false,
    }) async {
      await askExport(tester, rowMenu);
      expect(ticked(tester), [false, false, false, false]);
      for (final target in taps) {
        await tester.tap(target);
        await tester.pumpAndSettle();
      }
      expect(ticked(tester), expected);
      // "Export" has the focus, also once a row is tapped.
      if (enter) {
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
      } else {
        await pressExport(tester);
      }
      expect(asking(), isFalse);
    }

    // A row's name, its line and its box each tick its own part alone.
    await exportWith([find.text("Thinking")], [true, false, false, false]);
    await exportWith([find.text(rows[1].$2)], [false, true, false, false]);
    await exportWith(
      [find.byType(Checkbox).at(2)],
      [false, false, true, false],
    );
    await exportWith(
      [find.text("Technical details")],
      [false, false, false, true],
      enter: true,
    );
    await exportWith(
      [find.text("Thinking"), find.text("Tool use")],
      [true, true, false, false],
      enter: true,
    );
    // A second tap unticks.
    await exportWith(
      [find.text("Thinking"), find.text("Thinking")],
      [false, false, false, false],
      enter: true,
    );

    // Whether each file holds the thinking, the tools, the instructions and
    // the details.
    final asked = [
      for (final (:chat, :parts) in t.exported)
        (chat, parts.thinking, parts.tools, parts.instructions, parts.details),
    ];
    expect(asked, [
      ("a", true, false, false, false),
      ("a", false, true, false, false),
      ("a", false, false, true, false),
      ("a", false, false, false, true),
      ("a", true, true, false, false),
      ("a", false, false, false, false),
    ]);
  });

  // A phone shows the chats, with the row's menu.
  for (final (screen, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("each part's box is level with its name, $screen", (
      tester,
    ) async {
      await pumpApp(tester, TestSaver(chooses: false), size: size);
      await askExport(tester, rowMenu);
      final boxes = find.byType(Checkbox);
      for (final (i, (word, _)) in rows.indexed) {
        expect(
          tester.getCenter(boxes.at(i)).dy,
          closeTo(tester.getCenter(find.text(word)).dy, 1),
          reason: word,
        );
      }
    });
  }

  testWidgets("both menus offer Export once the device holds the chat", (
    tester,
  ) async {
    final t = await pumpApp(tester, TestSaver());
    // A new chat its home took, which the log doesn't have yet, then has.
    Future<void> show({required bool held}) async {
      t
        ..apply(ChatsUpdate(chats: [chatSummary("a", title, held: held)]))
        ..apply(
          ChatUpdate(
            chat: ChatView(
              id: "a",
              home: "cloud",
              title: title,
              run: RunView.idle,
              modelQuiet: false,
              pending: false,
              held: held,
              browser: false,
            ),
          ),
        );
      await tester.pumpAndSettle();
    }

    // The items of the menu that `open` opens, which this closes.
    Future<List<String>> itemsOf(
      Future<void> Function(WidgetTester tester) open,
    ) async {
      await open(tester);
      final shown = items(tester);
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();
      return shown;
    }

    const newChat = "New chat on this home";
    await show(held: false);
    expect(await itemsOf(chatMenu), [newChat, "Share feedback", "Delete"]);
    expect(await itemsOf(rowMenu), ["Rename", "Share feedback", "Delete"]);

    await show(held: true);
    expect(await itemsOf(chatMenu), [
      newChat,
      "Export",
      "Share feedback",
      "Delete",
    ]);
    expect(await itemsOf(rowMenu), [
      "Rename",
      "Export",
      "Share feedback",
      "Delete",
    ]);
  });

  testWidgets("the chat's menu starts a new chat on its home, as the web's: "
      "a fork of none of it", (tester) async {
    final t = await pumpApp(tester, TestSaver());
    await chatMenu(tester);
    await tester.tap(find.text("New chat on this home"));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const ForkIntent(chat: "a"));
  });
}
