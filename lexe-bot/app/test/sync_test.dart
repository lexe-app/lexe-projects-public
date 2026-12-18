// The sync's state under the chats: a quiet word while it connects, and
// while it is offline, the web's words for that and why, on lines of their
// own. A chat that waits while the device can't sync says so in its header.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ConnectingSyncState,
        ErrorKind,
        ErrorView,
        LiveSyncState,
        OfflineSyncState,
        ReadySessionView,
        RefusedSyncState,
        RunView,
        SessionUpdate,
        SyncState;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/sync.dart' show SyncOfflineLine;

import 'fake.dart';
import 'fixtures.dart';

/// The core's words while lexe.bot can't be reached.
const String unreachable = "Can't reach lexe.bot. Trying again.";

/// The server's words for a socket it refused, longer than a line.
const String refused =
    "An account may have at most 32 sockets open at a time: close the app on "
    "another device, or wait for one of its sockets to close";

/// The app in a window of `size`, signed in, with the sync `state`.
Future<TestStore> pumpApp(
  WidgetTester tester,
  SyncState state, {
  Size size = const Size(1280, 800),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(syncing(state));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

OfflineSyncState offline(String message) => OfflineSyncState(
  error: ErrorView(kind: ErrorKind.network, message: message),
);

/// The offline line's words, as drawn.
RenderParagraph words(WidgetTester tester, String text) =>
    tester.renderObject<RenderParagraph>(
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.text(text),
      ),
    );

void main() {
  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("offline, the words show on a line, whole in the tooltip "
        "($window)", (tester) async {
      await pumpApp(tester, offline(unreachable), size: size);
      expect(words(tester, "Offline, retrying").maxLines, isNull);
      expect(words(tester, unreachable).maxLines, 1);
      expect(find.byTooltip(unreachable), findsOne);
    });

    testWidgets("a chat that waits says it is offline, or not sent, in its "
        "header ($window)", (tester) async {
      final t = await pumpApp(tester, offline(unreachable), size: size);
      // A phone pushes the chat's page. The header's spinner never
      // settles, so the push is pumped for its length.
      await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
      t.openChat([]);
      t.apply(
        ChatUpdate(
          chat: ChatView(
            id: "a",
            home: "cloud",
            title: "Look at my notes",
            run: RunView.queued,
            waitingSince: DateTime.now().millisecondsSinceEpoch,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      Finder header(Finder finder) =>
          find.descendant(of: find.byType(ChatHeader), matching: finder);
      expect(header(find.text("Offline, retrying")), findsOne);
      expect(header(find.byType(Spinner)), findsOne);

      const error = ErrorView(kind: ErrorKind.other, message: "Out of step");
      t.apply(syncing(const RefusedSyncState(error: error)));
      await tester.pump();
      expect(header(find.text("Not sent")), findsOne);
      expect(header(find.byType(Spinner)), findsNothing);

      t.apply(
        const SessionUpdate(session: ReadySessionView(account: readyAccount)),
      );
      await tester.pump();
      expect(header(find.textContaining("Waiting for ")), findsOne);
    });

    testWidgets("words longer than the line are cut, and whole once tapped "
        "($window)", (tester) async {
      await pumpApp(tester, offline(refused), size: size);
      final cut = words(tester, refused);
      expect(cut.didExceedMaxLines, isTrue);
      final line = cut.size.height;
      expect(find.byTooltip(refused), findsOne);

      await tester.tap(find.byType(SyncOfflineLine));
      await tester.pump();
      final whole = words(tester, refused);
      expect(whole.didExceedMaxLines, isFalse);
      expect(whole.size.height, greaterThan(line));

      await tester.tap(find.byType(SyncOfflineLine));
      await tester.pump();
      expect(words(tester, refused).didExceedMaxLines, isTrue);
    });
  }

  testWidgets("connecting, a quiet word; live, nothing", (tester) async {
    final t = await pumpApp(tester, const ConnectingSyncState());
    expect(find.text("Connecting"), findsOne);
    expect(find.byType(SyncOfflineLine), findsOne);
    expect(
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.byType(Text),
      ),
      findsNothing,
    );

    t.apply(syncing(offline(unreachable)));
    await tester.pump();
    expect(find.text("Connecting"), findsNothing);
    expect(find.text("Offline, retrying"), findsOne);
    expect(find.text(unreachable), findsOne);

    t.apply(
      const SessionUpdate(session: ReadySessionView(account: readyAccount)),
    );
    await tester.pump();
    expect(find.text(unreachable), findsNothing);
  });

  testWidgets("a first sync lists the chats made here, and says the rest "
      "are loading", (tester) async {
    final t = await pumpApp(tester, const ConnectingSyncState());
    t.apply(syncing(const ConnectingSyncState(), firstSync: true));
    await tester.pump();
    expect(find.text("Loading chats…"), findsOne);
    expect(find.text("Your chats will show here."), findsNothing);

    t.apply(ChatsUpdate(chats: [chatSummary("a", "Plan a trip")]));
    await tester.pump();
    expect(find.text("Plan a trip"), findsOne);
    expect(find.text("Loading chats…"), findsOne);

    t.apply(syncing(const LiveSyncState()));
    await tester.pump();
    expect(find.text("Plan a trip"), findsOne);
    expect(find.text("Loading chats…"), findsNothing);

    t.apply(const ChatsUpdate(chats: []));
    await tester.pump();
    expect(find.text("Your chats will show here."), findsOne);
  });

  testWidgets("on the fake, lexe.bot out of reach says so", (tester) async {
    final store = startFake("sync_offline");
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(LexeBotApp(store: store));
    await untilShown(
      tester,
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.text(unreachable),
      ),
    );
  });
}
