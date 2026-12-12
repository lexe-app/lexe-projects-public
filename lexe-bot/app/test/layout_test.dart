import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ErrorKind,
        ErrorView,
        FailedHomeState,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        HomesUpdate,
        MemoryView,
        OpenChatIntent,
        WakeIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatPane, NewChatWelcome;
import 'package:lexe_bot/widget/blocks.dart' show AssistantMessage, UserMessage;
import 'package:lexe_bot/widget/chats.dart' show ChatTile, ChatsList;

import 'fixtures.dart';

Future<TestStore> pumpApp(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

void main() {
  testWidgets("a phone shows the chats, and pushes a chat", (tester) async {
    final t = await pumpApp(tester, const Size(390, 844));
    expect(find.byType(ChatsList), findsOneWidget);
    expect(find.byType(ChatPane), findsNothing);

    await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
    expect(t.dispatched.last, const OpenChatIntent(chat: "a"));
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();

    expect(find.byType(ChatsList), findsNothing);
    expect(find.byType(ChatPane), findsOneWidget);
    expect(find.byType(UserMessage), findsOneWidget);
    expect(find.byType(AssistantMessage), findsOneWidget);

    // Back to the chats, which closes the chat.
    await tester.tap(find.byTooltip("Chats"));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const OpenChatIntent());
    expect(find.byType(ChatsList), findsOneWidget);
  });

  testWidgets("a wide window shows the chats beside the chat", (tester) async {
    final t = await pumpApp(tester, const Size(1280, 800));
    expect(find.byType(ChatsList), findsOneWidget);
    expect(find.byType(NewChatWelcome), findsOneWidget);
    final sidebar = tester.getRect(find.byType(ChatsList));
    final pane = tester.getRect(find.byType(ChatPane));
    expect(sidebar.right <= pane.left, isTrue);

    await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
    expect(t.dispatched.last, const OpenChatIntent(chat: "a"));
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pump();

    expect(find.byType(ChatsList), findsOneWidget);
    expect(find.byType(UserMessage), findsOneWidget);
    final tile = tester.widget<ListTile>(
      find.descendant(
        of: find.widgetWithText(ChatTile, "Look at my notes"),
        matching: find.byType(ListTile),
      ),
    );
    expect(tile.selected, isTrue);
  });

  testWidgets("a failed cloud home offers to wake it again", (tester) async {
    final t = await pumpApp(tester, const Size(1280, 800));
    t.apply(
      const HomesUpdate(
        homes: [
          HomeView(
            id: "cloud",
            kind: HomeKind.cloud,
            name: "Cloud",
            selected: true,
            connections: [],
            connect: HomeConnectView(),
            files: HomeFilesView(changesFiles: false),
            memory: MemoryView(text: "", maxLen: 8000),
            secrets: HomeSecretsView(kept: []),
            state: FailedHomeState(
              error: ErrorView(kind: ErrorKind.other, message: "Too slow"),
            ),
          ),
        ],
      ),
    );
    await tester.pump();

    await tester.tap(find.text("Try again"));
    expect(t.dispatched.last, const WakeIntent(home: "cloud"));
  });
}
