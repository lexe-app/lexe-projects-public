// Deleting a chat, from its menu or its row's: the dialog says whether
// lexe.bot erases it, and what the app keeps of it goes with it, deleted here
// or on another device: its draft, its files and the pictures kept.

import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        ChatUpdate,
        ChatsUpdate,
        DeleteIntent,
        LockedSessionView,
        SessionUpdate;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/store.dart' show AttachedFile;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/sync.dart' show erasesDeleted, erasesEntries;

import 'fixtures.dart';

const String title = "Look at my notes";

/// The app in a wide window, signed in with chat `a` open.
Future<TestStore> pumpApp(WidgetTester tester) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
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

/// Chooses Delete from the menu that `open` opens.
Future<void> delete(
  WidgetTester tester,
  Future<void> Function(WidgetTester tester) open,
) async {
  await open(tester);
  await tester.tap(find.text("Delete"));
  await tester.pumpAndSettle();
  expect(find.text("Delete chat?"), findsOne);
}

/// A file of `name`, attached to the composer of draft `draft`.
Future<void> attach(TestStore t, String draft, String name) => t.store.attach(
  draft,
  name: name,
  size: 5,
  mediaType: "text/plain",
  read: () async => Uint8List(5),
);

void main() {
  testWidgets("both menus say the chat is erased only while lexe.bot erases "
      "deleted chats", (tester) async {
    final t = await pumpApp(tester);
    const kept =
        "“$title” is removed from all your devices. What the agent did "
        "stays done.";
    const erased =
        "“$title” is erased from all your devices and from lexe.bot's "
        "server, and can't be undone. What the agent did stays done.";
    for (final (erases, body) in [(false, kept), (true, erased)]) {
      t.apply(erasing(erases));
      await tester.pumpAndSettle();
      for (final open in [chatMenu, rowMenu]) {
        await delete(tester, open);
        expect(find.text(body), findsOne);
        await tester.tap(find.text("Cancel"));
        await tester.pumpAndSettle();
      }
    }
    expect(t.dispatched.whereType<DeleteIntent>(), isEmpty);

    await delete(tester, chatMenu);
    await tester.tap(find.widgetWithText(FilledButton, "Delete"));
    await tester.pumpAndSettle();
    expect(t.dispatched.whereType<DeleteIntent>().single.chat, "a");
  });

  test("the flags read as not erasing until the account is open", () {
    expect(erasesDeleted(null), false);
    expect(erasesDeleted(const LockedSessionView(account: "1234")), false);
    expect(erasesDeleted(erasing(false).session), false);
    expect(erasesDeleted(erasing(true).session), true);

    expect(erasesEntries(null), false);
    expect(erasesEntries(const LockedSessionView(account: "1234")), false);
    expect(erasesEntries(erasing(true).session), false);
    expect(erasesEntries(erasing(true, entries: true).session), true);
  });

  testWidgets("a deleted chat's draft and files go, deleted here or on "
      "another device, and only they", (tester) async {
    final t = await pumpApp(tester);
    final a = chatSummary("a", title);
    final b = chatSummary("b", "Plan the trip");
    t.apply(ChatsUpdate(chats: [a, b]));
    await tester.pumpAndSettle();

    // Chat a's draft, typed in its composer, chat b's and a new chat's, each
    // with a file.
    final box = find.descendant(
      of: find.byType(Composer),
      matching: find.byType(TextField),
    );
    await tester.enterText(box, "Half a thought");
    t.store.drafts["b"] = "Pack light";
    t.store.drafts[""] = "A new idea";
    for (final draft in ["a", "b", ""]) {
      await attach(t, draft, "notes-$draft.txt");
    }
    await tester.pumpAndSettle();
    expect(t.store.drafts, {
      "a": "Half a thought",
      "b": "Pack light",
      "": "A new idea",
    });
    bool attached(String draft) =>
        t.store.files(draft).value.single.state is AttachedFile;
    expect(["a", "b", ""].every(attached), true);

    // The client lists no chats while the account is locked, which deletes
    // none.
    t
      ..apply(
        SessionUpdate(session: LockedSessionView(account: readyAccount.number)),
      )
      ..apply(const ChatsUpdate(chats: []));
    await tester.pumpAndSettle();
    t
      ..apply(erasing(true))
      ..apply(ChatsUpdate(chats: [a, b]));
    await tester.pumpAndSettle();
    expect(t.store.drafts.length, 3);
    expect(["a", "b", ""].every(attached), true);

    // Deleted here: the client drops it from the list, and closes it.
    await delete(tester, chatMenu);
    await tester.tap(find.widgetWithText(FilledButton, "Delete"));
    t
      ..apply(ChatsUpdate(chats: [b]))
      ..apply(const ChatUpdate(chat: null));
    await tester.pumpAndSettle();
    expect(t.store.drafts, {"b": "Pack light", "": "A new idea"});
    expect(t.store.files("a").value, isEmpty);
    expect(["b", ""].every(attached), true);
    // The composer shows a new chat's draft.
    expect(find.text("A new idea"), findsOne);

    // Deleted on another device: the list drops it.
    t.apply(const ChatsUpdate(chats: []));
    await tester.pumpAndSettle();
    expect(t.store.drafts, {"": "A new idea"});
    expect(t.store.files("b").value, isEmpty);
    expect(attached(""), true);
  });

  testWidgets("an upload under way doesn't bring a deleted chat's file back", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    final uploaded = Future<void>.delayed(const Duration(seconds: 1));
    t.answerAttach = (name, mediaType, data) async {
      await uploaded;
      return AttachmentView(
        hash: "hash-$name",
        name: name,
        mediaType: mediaType,
        size: data.length,
      );
    };
    final upload = attach(t, "a", "notes.txt");
    await tester.pump();
    expect(t.attached, ["notes.txt"]);

    t.apply(const ChatsUpdate(chats: []));
    await tester.pump(const Duration(seconds: 1));
    await upload;
    expect(t.store.files("a").value, isEmpty);
  });

  test("a draft carried over an update goes once its chat's deletion is "
      "read", () {
    final t = TestStore(
      carried: (
        account: readyAccount.number,
        drafts: {"a": "Half a thought", "": "A new idea"},
      ),
    );
    t.signIn();
    expect(t.store.drafts.length, 2);
    t.apply(const ChatsUpdate(chats: []));
    expect(t.store.drafts, {"": "A new idea"});
  });

  test("a deleted chat takes the pictures kept with it", () async {
    final t = TestStore()..signIn();
    t.answerDownload = (_) async => Uint8List(1);
    const picture = AttachmentView(
      hash: "h",
      name: "shot.png",
      mediaType: "image/png",
      size: 1,
    );
    await t.store.picture(picture);
    await t.store.picture(picture);
    expect(t.downloaded, ["h"]);

    t.apply(const ChatsUpdate(chats: []));
    await t.store.picture(picture);
    expect(t.downloaded, ["h", "h"]);
  });
}
