// A halted home, wherever it shows, and starting it over.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ComputerView,
        ConnectingHomeState,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        HaltedHomeState,
        HomeKind,
        HomeView,
        HomesUpdate,
        OnlineHomeState,
        OpenChatIntent,
        PendingSendBlockContent,
        RunView,
        SelectHomeIntent,
        StartOverIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane, runStatus;
import 'package:lexe_bot/widget/chats.dart' show ChatMarker, ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart'
    show HaltNotice, HomeDot, HomeTile, haltOf;

import 'fake.dart';
import 'fixtures.dart';
import 'homes_test.dart' show homeLine, openHome;
import 'settings_fixture.dart' show overviewSettings;

const halted = HaltedHomeState(halt: halt);

/// The app in a wide window, signed in, with the cloud home halted.
Future<TestStore> pumpHalted(WidgetTester tester) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  t.apply(HomesUpdate(homes: cloudIn(halted)));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

/// `finder`, within the cloud home's tile.
Finder inTile(Finder finder) => find.descendant(
  of: find.widgetWithText(HomeTile, "Cloud"),
  matching: finder,
);

/// `finder`, within the chat pane.
Finder inPane(Finder finder) =>
    find.descendant(of: find.byType(ChatPane), matching: finder);

/// Opens chat `a` of the cloud home, with a message sent before it halted,
/// whose request has a figure.
Future<void> openHalted(WidgetTester tester, TestStore t) async {
  t.apply(
    ChatsUpdate(
      chats: [
        ChatSummary(
          id: "a",
          home: "cloud",
          title: "Look at my notes",
          updatedAt: DateTime(2026, 11, 13, 9).millisecondsSinceEpoch,
          run: RunView.halted,
          pending: false,
          held: true,
          unread: false,
        ),
      ],
    ),
  );
  t.openChat([
    userBlock("1", "Look at my notes"),
    replyBlock("2", "They're in notes.md."),
    const Block(
      key: "3",
      content: PendingSendBlockContent(
        text: "And the old ones?",
        inlines: [],
        attachments: [],
        continues: false,
      ),
    ),
  ]);
  t.apply(
    const ChatUpdate(
      chat: ChatView(
        id: "a",
        home: "cloud",
        title: "Look at my notes",
        run: RunView.halted,
        modelQuiet: false,
        cost: researchCost,
        pending: false,
        held: true,
        browser: false,
      ),
    ),
  );
  await tester.pump();
}

void main() {
  testWidgets("its line and tile say why, as a failed home's do, with no "
      "wake", (tester) async {
    final t = await pumpHalted(tester);
    expect(
      find.descendant(of: homeLine("Cloud"), matching: find.text(halt.title)),
      findsOne,
    );
    await openHome(tester, "Cloud");
    expect(inTile(find.text(halt.title)), findsOne);
    expect(inTile(find.text(halt.body)), findsOne);
    final buttons = inTile(find.byType(OutlinedButton)).evaluate();
    expect(buttons.map((e) => (e.widget as OutlinedButton).child), [
      isA<Text>().having((text) => text.data, "label", halt.action),
    ]);

    // Its dot is a failed home's.
    Color dot() {
      final box = tester.widget<Container>(
        find.descendant(
          of: inTile(find.byType(HomeDot)),
          matching: find.byType(Container),
        ),
      );
      return (box.decoration! as BoxDecoration).color!;
    }

    final color = dot();
    t.apply(
      HomesUpdate(
        homes: cloudIn(
          const FailedHomeState(
            error: ErrorView(kind: ErrorKind.other, message: "Too slow"),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(dot(), color);
  });

  testWidgets("starts over once its question is confirmed, and waits", (
    tester,
  ) async {
    final t = await pumpHalted(tester);
    await openHome(tester, "Cloud");
    Future<void> ask() async {
      await tester.tap(inTile(find.text(halt.action)));
      await tester.pumpAndSettle();
      expect(find.text(halt.confirm), findsOne);
    }

    await ask();
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    expect(find.text(halt.confirm), findsNothing);
    expect(t.dispatched.whereType<StartOverIntent>(), isEmpty);

    await ask();
    await tester.tap(find.widgetWithText(FilledButton, halt.action));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const StartOverIntent(home: "cloud"));
    // The core says when it starts over, so the notice stays till then.
    expect(inTile(find.text(halt.body)), findsOne);
  });

  testWidgets("a new chat on it has the notice for a composer, until another "
      "home is chosen", (tester) async {
    final t = await pumpHalted(tester);
    expect(inPane(find.byType(HaltNotice)), findsOne);
    expect(find.byType(Composer), findsNothing);

    // The chooser says why too.
    await tester.tap(find.byTooltip("Where new chats run"));
    await tester.pumpAndSettle();
    expect(find.text("Cloud · ${halt.title}"), findsOne);
    await tester.tap(find.textContaining("Work laptop · "));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const SelectHomeIntent(home: "laptop"));

    t.apply(HomesUpdate(homes: cloudIn(halted, selected: "laptop")));
    await tester.pump();
    expect(inPane(find.byType(HaltNotice)), findsNothing);
    expect(find.byType(Composer), findsOne);
  });

  testWidgets("a chat on it shows its messages and the notice, and the halt "
      "as its run", (tester) async {
    final t = await pumpHalted(tester);
    await openHalted(tester, t);
    for (final text in ["Look at my notes", "And the old ones?"]) {
      expect(inPane(find.text(text, findRichText: true)), findsWidgets);
    }
    expect(inPane(find.byType(HaltNotice)), findsOne);
    expect(find.byType(Composer), findsNothing);
    // The send it holds is sent, not sending.
    expect(inPane(find.text("Sending")), findsNothing);

    // Its header says why, with no spinner, and not what the request has
    // cost, as it waits.
    final header = find.byType(ChatHeader);
    expect(
      find.descendant(of: header, matching: find.text(halt.title)),
      findsOne,
    );
    expect(
      find.descendant(of: header, matching: find.byType(Spinner)),
      findsNothing,
    );
    expect(
      find.descendant(of: header, matching: find.textContaining("credit")),
      findsNothing,
    );

    // Its line has the marker of a chat that waits for the user, in the
    // halt's words.
    final tile = find.widgetWithText(ChatTile, "Look at my notes");
    expect(
      find.descendant(of: tile, matching: find.textContaining(halt.title)),
      findsOne,
    );
    expect(
      find.descendant(of: tile, matching: find.byTooltip(halt.title)),
      findsOne,
    );
    expect(
      find.descendant(of: tile, matching: find.byType(Spinner)),
      findsNothing,
    );
    final asked = ChatSummary(
      id: "b",
      home: "cloud",
      title: "New",
      updatedAt: 0,
      run: RunView.halted,
      pending: true,
      held: false,
      unread: false,
    );
    expect(ChatMarker.of(asked), ChatMarker.you);
  });

  testWidgets("starts over as the core says, and composes once online", (
    tester,
  ) async {
    final t = await pumpHalted(tester);
    await openHalted(tester, t);
    await tester.tap(inPane(find.text(halt.action)));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, halt.action));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const StartOverIntent(home: "cloud"));
    expect(inPane(find.byType(HaltNotice)), findsOne);

    // Starting over, the home connects, and the notice goes.
    t.apply(HomesUpdate(homes: cloudIn(const ConnectingHomeState())));
    await tester.pump();
    expect(find.byType(HaltNotice), findsNothing);
    expect(
      find.descendant(of: homeLine("Cloud"), matching: find.text(halt.title)),
      findsNothing,
    );

    // Its held send is queued again, so on its way.
    t.apply(
      const ChatUpdate(
        chat: ChatView(
          id: "a",
          home: "cloud",
          title: "Look at my notes",
          run: RunView.queued,
          modelQuiet: false,
          pending: false,
          held: true,
          browser: false,
        ),
      ),
    );
    await tester.pump();
    expect(inPane(find.text("Sending")), findsOne);

    t.apply(
      HomesUpdate(
        homes: cloudIn(const OnlineHomeState(computer: ComputerView.ready)),
      ),
    );
    await tester.pump();
    expect(find.byType(Composer), findsOne);
  });

  test("on the fake, its chat waits, and runs once it starts over", () async {
    final store = startFake("home_halted");
    HomeView? cloud() => store.homes.value
        .where((home) => home.kind == HomeKind.cloud)
        .firstOrNull;
    ChatSummary? packing() =>
        store.chats.value.where((chat) => chat.title == "Packing").firstOrNull;
    await until(
      () => haltOf(cloud()) != null && packing()?.run == RunView.halted,
    );
    expect(ChatMarker.of(packing()!), ChatMarker.you);

    store.dispatch(OpenChatIntent(chat: packing()!.id));
    await until(() => store.chat.value?.id == packing()!.id);
    expect(runStatus(store.chat.value!, cloud()), haltOf(cloud())!.title);

    store.dispatch(StartOverIntent(home: cloud()!.id));
    await until(() => cloud()!.state is ConnectingHomeState);
    await until(() => cloud()!.state is OnlineHomeState);
    await until(() => packing()!.run == RunView.idle);
    expect(ChatMarker.of(packing()!), isNull);
  });
}
