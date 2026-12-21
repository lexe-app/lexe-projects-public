// A chat's export, from the chat's menu and its row's, which offer it once
// the device holds the chat: the dialog that asks which file, Normal or
// Debug, which exports nothing once closed with neither; the name the saver
// is offered and the bytes it is given, kept where the user chose on a
// desktop or handed over on a phone; a save dialog closed with no place,
// which shows nothing; and a failure, which shows. The chat's menu also
// starts a new chat on the chat's home.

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
        ExportDetail,
        ForkIntent,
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

/// Chooses Export from the menu that `open` opens, which asks which file.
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

/// Exports from the menu that `open` opens, with Normal chosen.
Future<void> export(
  WidgetTester tester,
  Future<void> Function(WidgetTester tester) open,
) async {
  await askExport(tester, open);
  await pressExport(tester);
}

/// The file the dialog has chosen.
ExportDetail? chosen(WidgetTester tester) => tester
    .widget<RadioGroup<ExportDetail>>(find.byType(RadioGroup<ExportDetail>))
    .groupValue;

/// Whether the dialog that asks which file shows.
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
    expect(t.exported, [(chat: "a", detail: ExportDetail.normal)]);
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
    expect(t.exported, [(chat: "a", detail: ExportDetail.normal)]);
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

  testWidgets("both menus ask which file, Normal chosen as it opens; "
      "Cancel, a tap outside and Escape export nothing", (tester) async {
    final t = await pumpApp(tester, TestSaver(chooses: false));
    await askExport(tester, chatMenu);
    expect(asking(), isTrue);
    final choices = find.byType(RadioGroup<ExportDetail>);
    for (final words in [
      "Normal",
      "The messages, and each tool by name.",
      "Debug",
      "Also each tool's input and result, the model's reasoning, and its "
          "instructions. May hold the contents of mail and files that the "
          "chat read.",
    ]) {
      expect(
        find.descendant(of: choices, matching: find.text(words)),
        findsOne,
      );
    }
    expect(chosen(tester), ExportDetail.normal);
    await tester.tap(find.widgetWithText(TextButton, "Cancel"));
    await tester.pumpAndSettle();
    expect(asking(), isFalse);

    await askExport(tester, rowMenu);
    expect(chosen(tester), ExportDetail.normal);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(asking(), isFalse);

    await askExport(tester, chatMenu);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(asking(), isFalse);
    expect(t.exported, isEmpty);
  });

  testWidgets("Export, or Enter, exports the file chosen: Debug once chosen, "
      "and Normal again as the dialog opens again", (tester) async {
    final t = await pumpApp(tester, TestSaver(chooses: false));
    await askExport(tester, rowMenu);
    await tester.tap(find.text("Debug"));
    await tester.pumpAndSettle();
    expect(chosen(tester), ExportDetail.debug);
    await pressExport(tester);
    expect(asking(), isFalse);
    expect(t.exported, [(chat: "a", detail: ExportDetail.debug)]);

    await askExport(tester, chatMenu);
    expect(chosen(tester), ExportDetail.normal);
    // "Export" has the focus.
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(asking(), isFalse);
    expect(t.exported, [
      (chat: "a", detail: ExportDetail.debug),
      (chat: "a", detail: ExportDetail.normal),
    ]);
  });

  // A phone shows the chats, with the row's menu.
  for (final (screen, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("each choice's radio is level with its name, $screen", (
      tester,
    ) async {
      await pumpApp(tester, TestSaver(chooses: false), size: size);
      await askExport(tester, rowMenu);
      final radios = find.byType(Radio<ExportDetail>);
      for (final (i, word) in ["Normal", "Debug"].indexed) {
        expect(
          tester.getCenter(radios.at(i)).dy,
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
