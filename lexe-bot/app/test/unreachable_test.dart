// A home the client can't reach, wherever it shows: its tile, the chooser of
// a new chat's home, and a chat whose request waits on it. A chat waiting on
// a cloud home whose wake failed says so in the same place.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ComputerView,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        HomeKind,
        HomeView,
        HomesUpdate,
        OnlineHomeState,
        PendingSendBlockContent,
        RunView,
        UnreachableHomeState,
        WakeIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane;
import 'package:lexe_bot/style.dart' show LxIcons;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart'
    show
        FailedWakeNotice,
        HomeDot,
        HomeTile,
        UnreachableNotice,
        homeStatus,
        unreachableWords;

import 'fake.dart';
import 'fixtures.dart';
import 'homes_test.dart' show homeLine, openHome;
import 'settings_fixture.dart' show overviewSettings;

const unreachable = UnreachableHomeState(
  error: ErrorView(
    kind: ErrorKind.rateLimited,
    message: "lexe.bot's server is busy right now",
  ),
);

/// The core's words, and that the client tries again.
const words = "lexe.bot's server is busy right now. Trying again.";

/// The app in a window of `size`, signed in, with the cloud home
/// unreachable.
Future<TestStore> pumpUnreachable(
  WidgetTester tester, {
  Size size = const Size(1280, 800),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  t.apply(HomesUpdate(homes: cloudIn(unreachable)));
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

/// `finder`, within the open chat's header.
Finder inHeader(Finder finder) =>
    find.descendant(of: find.byType(ChatHeader), matching: finder);

/// Opens chat `a` of the cloud home in `run`, with a message waiting to be
/// sent if `pending`.
Future<void> openChat(
  WidgetTester tester,
  TestStore t, {
  required RunView run,
  required bool pending,
}) async {
  t.apply(
    ChatsUpdate(
      chats: [
        ChatSummary(
          id: "a",
          home: "cloud",
          title: "Look at my notes",
          updatedAt: DateTime(2026, 11, 13, 9).millisecondsSinceEpoch,
          run: run,
          pending: pending,
          held: !pending,
          unread: false,
        ),
      ],
    ),
  );
  t.openChat([
    userBlock("1", "Look at my notes"),
    replyBlock("2", "They're in notes.md."),
    if (pending)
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
    ChatUpdate(
      chat: ChatView(
        id: "a",
        home: "cloud",
        title: "Look at my notes",
        run: run,
        modelQuiet: false,
        pending: pending,
        held: !pending,
        browser: false,
      ),
    ),
  );
  await tester.pump();
}

void main() {
  test("says the core's words, then that it tries again", () {
    String? said(String message) => unreachableWords(
      cloudIn(
        UnreachableHomeState(
          error: ErrorView(kind: ErrorKind.other, message: message),
        ),
      ).first,
    );
    expect(said("lexe.bot's server is busy right now"), words);
    // With one full stop.
    expect(said("The session broke."), "The session broke. Trying again.");
  });

  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("its tile says it can't reach it, why, and that it tries "
        "again, with no wake, and its line nothing ($window)", (tester) async {
      await pumpUnreachable(tester, size: size);
      expect(
        find.descendant(of: homeLine("Cloud"), matching: find.byType(Text)),
        findsOne,
      );
      await openHome(tester, "Cloud");
      expect(inTile(find.text("Can't reach")), findsOne);
      expect(inTile(find.text(words)), findsOne);
      expect(inTile(find.byType(OutlinedButton)), findsNothing);
      expect(find.textContaining("Couldn't wake"), findsNothing);
    });
  }

  testWidgets("its dot is a failed home's", (tester) async {
    final t = await pumpUnreachable(tester);
    await openHome(tester, "Cloud");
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

  testWidgets("the chooser of a new chat's home says can't reach by its name", (
    tester,
  ) async {
    await pumpUnreachable(tester);
    // No request waits on it yet, so the new chat has no notice.
    expect(find.byType(UnreachableNotice), findsNothing);
    expect(find.byType(Composer), findsOne);

    await tester.tap(find.byTooltip("Where new chats run"));
    await tester.pumpAndSettle();
    expect(find.text("Cloud · Can't reach"), findsOne);
  });

  for (final (run, pending) in [
    (RunView.idle, true),
    (RunView.queued, false),
  ]) {
    testWidgets("a chat whose request waits on it says why, in place of what "
        "it waits for (${run.name})", (tester) async {
      final t = await pumpUnreachable(tester);
      await openChat(tester, t, run: run, pending: pending);

      final notice = inPane(find.byType(UnreachableNotice));
      expect(notice, findsOne);
      for (final text in ["Can't reach Cloud", words]) {
        expect(
          find.descendant(of: notice, matching: find.text(text)),
          findsOne,
        );
      }
      // Under the blocks, over the composer, which still takes a message.
      final top = tester.getTopLeft(notice).dy;
      expect(top, lessThan(tester.getTopLeft(find.byType(Composer)).dy));
      // Its header says nothing more, and nothing offers a wake.
      for (final text in ["Waiting for Cloud", "Queued", "Can't reach"]) {
        expect(inHeader(find.text(text)), findsNothing);
      }
      expect(inPane(find.textContaining("Couldn't wake")), findsNothing);
      expect(inPane(find.text("Try again")), findsNothing);
      // Its message waits for the home, with nothing running to send it.
      if (pending) {
        expect(inPane(find.text("Waiting for Cloud")), findsOne);
        expect(inPane(find.byIcon(LxIcons.pending)), findsNothing);
      }

      // Once it is reached, the chat waits as before, and the message is
      // on its way.
      t.apply(
        HomesUpdate(
          homes: cloudIn(const OnlineHomeState(computer: ComputerView.ready)),
        ),
      );
      await tester.pump();
      expect(notice, findsNothing);
      if (pending) {
        expect(inPane(find.text("Sending")), findsOne);
        expect(inPane(find.byIcon(LxIcons.pending)), findsOne);
      }
    });
  }

  testWidgets("a chat whose request waits on a cloud home whose wake failed "
      "says why over the composer, and Try again wakes it", (tester) async {
    final t = await pumpUnreachable(tester);
    const why = "The cloud home's new host failed to start. Try again.";
    t.apply(
      HomesUpdate(
        homes: cloudIn(
          const FailedHomeState(
            error: ErrorView(kind: ErrorKind.other, message: why),
          ),
        ),
      ),
    );
    await openChat(tester, t, run: RunView.queued, pending: false);

    final notice = inPane(find.byType(FailedWakeNotice));
    expect(notice, findsOne);
    for (final text in ["Couldn't wake Cloud", why]) {
      expect(find.descendant(of: notice, matching: find.text(text)), findsOne);
    }
    final top = tester.getTopLeft(notice).dy;
    expect(top, lessThan(tester.getTopLeft(find.byType(Composer)).dy));
    expect(inHeader(find.text("Couldn't wake Cloud")), findsNothing);

    await tester.tap(
      find.descendant(of: notice, matching: find.text("Try again")),
    );
    expect(t.dispatched.whereType<WakeIntent>().single.home, "cloud");
  });

  for (final run in [RunView.idle, RunView.thinking]) {
    testWidgets("a chat with no request waiting on it has no notice "
        "(${run.name})", (tester) async {
      final t = await pumpUnreachable(tester);
      await openChat(tester, t, run: run, pending: false);
      expect(
        inPane(find.text("They're in notes.md.", findRichText: true)),
        findsOne,
      );
      expect(find.byType(UnreachableNotice), findsNothing);
    });
  }

  test("on the fake, the cloud home can't be reached, as it says", () async {
    final store = startFake("home_unreachable");
    HomeView? cloud() => store.homes.value
        .where((home) => home.kind == HomeKind.cloud)
        .firstOrNull;
    await until(() => cloud()?.state is UnreachableHomeState);
    expect(homeStatus(cloud()!, store.readCredit), "Can't reach");
    expect(unreachableWords(cloud()), words);
  });
}
