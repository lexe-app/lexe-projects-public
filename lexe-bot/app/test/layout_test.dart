import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ErrorKind,
        ErrorView,
        FailedHomeState,
        HitsSearchView,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        HomesUpdate,
        MemoryView,
        OpenChatIntent,
        PlainNewChatView,
        SearchUpdate,
        WakeIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatPane, NewChatWelcome;
import 'package:lexe_bot/style.dart' show LxIcons;
import 'package:lexe_bot/widget/blocks.dart' show AssistantMessage, UserMessage;
import 'package:lexe_bot/widget/chats.dart'
    show ChatSearchField, ChatTile, ChatsList, NewChatTile;
import 'package:lexe_bot/widget/homes.dart' show HomeLine, HomeTile;

import 'fixtures.dart';
import 'homes_test.dart' show openHome;
import 'settings_fixture.dart' show overviewSettings;

Future<TestStore> pumpApp(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

void main() {
  for (final (place, window, iconSize) in [
    ("sidebar", const Size(1280, 800), 20.0),
    ("app bar", const Size(390, 844), 24.0),
  ]) {
    testWidgets("the Settings icon matches its $place", (tester) async {
      await pumpApp(tester, window);
      expect(
        tester.getSize(find.byIcon(LxIcons.settings)),
        Size.square(iconSize),
      );
      expect(
        tester.getSize(find.byIcon(LxIcons.routines)),
        Size.square(iconSize),
      );
      if (place == "app bar") {
        expect(
          tester.getSize(find.byIcon(LxIcons.files)),
          Size.square(iconSize),
        );
      }
    });
  }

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

  testWidgets("a wide window has New chat between the search and the chats", (
    tester,
  ) async {
    final t = await pumpApp(tester, const Size(1280, 800));
    final row = find.byType(NewChatTile);
    ListTile tile() => tester.widget<ListTile>(
      find.descendant(of: row, matching: find.byType(ListTile)),
    );
    final search = tester.getRect(find.byType(ChatSearchField));
    final chat = tester.getRect(find.byType(ChatTile).first);
    expect(search.bottom <= tester.getRect(row).top, isTrue);
    expect(tester.getRect(row).bottom <= chat.top, isTrue);
    expect(tile().selected, isTrue);

    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pump();
    expect(tile().selected, isFalse);
    await tester.tap(row);
    expect(t.dispatched.last, const OpenChatIntent());

    // The chats found show in the chats' place, and so in its own.
    t.apply(
      const SearchUpdate(
        search: HitsSearchView(query: "notes", hits: [], more: false),
      ),
    );
    await tester.pump();
    expect(row, findsNothing);
  });

  testWidgets("a phone's New chat is the button under the chats", (
    tester,
  ) async {
    await pumpApp(tester, const Size(390, 844));
    expect(find.byType(NewChatTile), findsNothing);
    expect(find.widgetWithText(FilledButton, "New chat"), findsOneWidget);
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

  testWidgets("a phone lists the chats first, then a line per home, which "
      "opens Settings at it", (tester) async {
    await pumpApp(tester, const Size(390, 844));
    double top(Finder finder) => tester.getTopLeft(finder).dy;
    final homes = top(find.text("HOMES"));
    expect(top(find.text("CHATS")), lessThan(homes));
    expect(top(find.byType(ChatTile).last), lessThan(homes));
    expect(find.byType(HomeLine), findsExactly(2));
    expect(find.byType(HomeTile), findsNothing);

    await openHome(tester, "Work laptop");
    expect(find.widgetWithText(TextButton, "Settings"), findsOne);
    final tile = tester.getRect(find.widgetWithText(HomeTile, "Work laptop"));
    expect(tile.top >= 0 && tile.bottom <= 844, isTrue);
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
            connectors: [],
            connect: HomeConnectView(),
            newChat: PlainNewChatView(suggestions: []),
            files: HomeFilesView(changesFiles: false, hasTrash: false),
            memory: MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
            secrets: HomeSecretsView(kept: [], setsUses: false),
            state: FailedHomeState(
              error: ErrorView(kind: ErrorKind.other, message: "Too slow"),
            ),
          ),
        ],
      ),
    );
    await openHome(tester, "Cloud");

    await tester.tap(find.text("Try again"));
    expect(t.dispatched.last, const WakeIntent(home: "cloud"));
  });
}
