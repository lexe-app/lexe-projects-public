// A chat's export, from the chat's menu and its row's, which offer it once
// the device holds the chat: the name the saver is offered and the bytes it
// is given, kept where the user chose on a desktop or handed over on a phone;
// a dialog closed with no place, which shows nothing; and a failure, which
// shows. The chat's menu also starts a new chat on the chat's home.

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
        ForkIntent,
        RunView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;

import 'fake.dart' show TestSaver, drawUntil;
import 'fixtures.dart';

const String title = "Look at my notes";
const String name = "$title.md";
final Uint8List markdown = utf8.encode("# $title\n\nExported from lexe.bot.\n");

/// The app in a wide window, signed in with its chat open, saving with
/// `saver`, whose export of chat `a` is [markdown].
Future<TestStore> pumpApp(WidgetTester tester, TestSaver saver) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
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

/// Chooses Export from the menu that `open` opens.
Future<void> export(
  WidgetTester tester,
  Future<void> Function(WidgetTester tester) open,
) async {
  await open(tester);
  expect(items(tester), contains("Export"));
  await tester.tap(find.text("Export"));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets("the chat's menu saves it where the user chose, as on a "
      "desktop", (tester) async {
    final saver = TestSaver();
    final t = await pumpApp(tester, saver);
    await export(tester, chatMenu);
    final file = File("${saver.folder.path}/$name");
    bool saved() => file.existsSync() && file.lengthSync() == markdown.length;
    await drawUntil(tester, saved, what: "the file");
    expect(t.exported, ["a"]);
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
    expect(t.exported, ["a"]);
    expect(saver.suggested, [name]);
    expect(File(saver.handedOver.single).readAsBytesSync(), markdown);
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
    expect(await itemsOf(chatMenu), [newChat, "Delete"]);
    expect(await itemsOf(rowMenu), ["Rename", "Delete"]);

    await show(held: true);
    expect(await itemsOf(chatMenu), [newChat, "Export", "Delete"]);
    expect(await itemsOf(rowMenu), ["Rename", "Export", "Delete"]);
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
