// A reply the user hasn't seen marks its chat's row with a dot, until the
// chat opens.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CronScheduleView,
        FreshRoutineChatView,
        HomeKind,
        RunRoutineIntent,
        SaveRoutineIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;

import 'fake.dart' show drawUntil, startFake, until, untilShown;

void main() {
  testWidgets("a routine's reply marks its chat until it opens, on the "
      "fake", (tester) async {
    final store = (await tester.runAsync(() async {
      final store = startFake("signed_in");
      await until(
        () =>
            store.chats.value.isNotEmpty &&
            store.homes.value.any((home) => home.kind == HomeKind.cloud),
      );
      return store;
    }))!;
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(LexeBotApp(store: store));
    await untilShown(tester, find.byType(ChatTile));
    final dot = find.byTooltip("New reply");
    expect(dot, findsNothing);

    // Seeing a chat writes the account's first read, after which a reply
    // can be unread.
    await tester.tap(find.widgetWithText(ChatTile, "Tidy Downloads"));
    await drawUntil(
      tester,
      () => store.chat.value?.title == "Tidy Downloads",
      what: "the chat open",
    );

    // A routine runs on the cloud home while that chat shows.
    final cloud = store.homes.value.firstWhere(
      (home) => home.kind == HomeKind.cloud,
    );
    store.dispatch(
      SaveRoutineIntent(
        home: cloud.id,
        schedule: const CronScheduleView(expr: "0 9 * * *", tz: "UTC"),
        // A quick reply, which ends the turn without a call.
        prompt: "Say hello, quick",
        posts: const FreshRoutineChatView(),
        enabled: true,
        auto: false,
      ),
    );
    await drawUntil(tester, () => store.routines.value.length == 1);
    store.dispatch(RunRoutineIntent(id: store.routines.value.single.id));
    await untilShown(tester, dot);
    expect(dot, findsOne);
    final replied = store.chats.value.where((chat) => chat.unread).single;

    await tester.tap(find.ancestor(of: dot, matching: find.byType(ChatTile)));
    await drawUntil(tester, () => dot.evaluate().isEmpty, what: "the dot gone");
    expect(store.chat.value?.id, replied.id);
    expect(store.chats.value.where((chat) => chat.unread), isEmpty);
  });
}
