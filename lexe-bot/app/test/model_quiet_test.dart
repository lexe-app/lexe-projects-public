// A thinking turn whose home has said nothing of it for a while: its chat's
// header says it still waits for the model, in place of "Thinking", and a
// note over the composer says what to do, until something comes. Either
// way, the header counts how long the turn has waited, and says what its
// request has cost once that has a figure.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatUpdate,
        ChatView,
        ComputerView,
        CostView,
        HomesUpdate,
        OnlineHomeState,
        RunView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane, runStatus;
import 'package:lexe_bot/widget/blocks.dart' show StreamingDot;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'fixtures.dart';

const String quietStatus = "Still waiting for the model";

const String quietNote =
    "The model can stay silent for minutes. Press Stop to try again, or pick "
    "another model.";

const OnlineHomeState online = OnlineHomeState(computer: ComputerView.ready);

/// Chat `a`, its run `run` since `since`, quiet if `quiet`, its request
/// having cost `cost` so far.
ChatView chatIn(
  RunView run, {
  bool quiet = false,
  int? since,
  CostView? cost,
}) => ChatView(
  id: "a",
  home: "cloud",
  title: "Look at my notes",
  run: run,
  waitingSince: since,
  modelQuiet: quiet,
  pending: false,
  held: true,
  browser: false,
  cost: cost,
);

/// The app in a window of `size`, signed in, with the cloud home online and
/// chat `a` open with `blocks`, thinking.
Future<TestStore> pumpThinking(
  WidgetTester tester, {
  Size size = const Size(1280, 800),
  required List<Block> blocks,
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(HomesUpdate(homes: cloudIn(online)));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();

  // A phone pushes the chat's page. The header's spinner never settles, so
  // the push is pumped for its length.
  await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
  t.openChat(blocks);
  t.apply(ChatUpdate(chat: chatIn(RunView.thinking)));
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  return t;
}

/// `finder`, within the chat's header.
Finder inHeader(Finder finder) =>
    find.descendant(of: find.byType(ChatHeader), matching: finder);

void main() {
  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("a thinking chat says it still waits for the model while it "
        "is quiet, with its spinner ($window)", (tester) async {
      final t = await pumpThinking(
        tester,
        size: size,
        blocks: [userBlock("1", "Look at my notes")],
      );
      void expectStatus(String shown, String hidden) {
        expect(inHeader(find.text(shown)), findsOne);
        expect(inHeader(find.text(hidden)), findsNothing);
        expect(inHeader(find.byType(Spinner)), findsOne);
        final quiet = shown == quietStatus;
        expect(find.text(quietNote), quiet ? findsOne : findsNothing);
      }

      expectStatus("Thinking", quietStatus);

      t.apply(ChatUpdate(chat: chatIn(RunView.thinking, quiet: true)));
      await tester.pump();
      expectStatus(quietStatus, "Thinking");
      // Over the composer, whose Stop it names.
      expect(
        tester.getTopLeft(find.text(quietNote)).dy,
        lessThan(tester.getTopLeft(find.byType(Composer)).dy),
      );

      // Something came from the home.
      t.apply(ChatUpdate(chat: chatIn(RunView.thinking)));
      await tester.pump();
      expectStatus("Thinking", quietStatus);
    });
  }

  testWidgets("an answer that began and then went quiet keeps its dot, and "
      "the header says it still waits", (tester) async {
    final t = await pumpThinking(
      tester,
      blocks: [
        userBlock("1", "Look at my notes"),
        replyBlock("2", "They're in", streaming: true),
      ],
    );
    t.apply(ChatUpdate(chat: chatIn(RunView.thinking, quiet: true)));
    await tester.pump();
    expect(inHeader(find.text(quietStatus)), findsOne);
    expect(
      find.descendant(
        of: find.byType(ChatPane),
        matching: find.byType(StreamingDot),
      ),
      findsOne,
    );
  });

  testWidgets("the header counts how long the turn has waited, quiet or not, "
      "but not while it waits for the user", (tester) async {
    final t = await pumpThinking(
      tester,
      blocks: [userBlock("1", "Look at my notes")],
    );
    // Hours ago, so the count holds however long the test takes.
    final since = DateTime.now()
        .subtract(const Duration(hours: 2))
        .millisecondsSinceEpoch;
    Future<void> show(RunView run, {bool quiet = false}) async {
      t.apply(
        ChatUpdate(
          chat: chatIn(run, quiet: quiet, since: since),
        ),
      );
      await tester.pump();
    }

    await show(RunView.thinking);
    expect(inHeader(find.textContaining("Thinking · 2 h")), findsOne);
    await show(RunView.thinking, quiet: true);
    expect(inHeader(find.textContaining("$quietStatus · 2 h")), findsOne);
    // The approval's card asks, and the header says nothing.
    await show(RunView.waitingApproval);
    expect(inHeader(find.text("Waiting for you")), findsNothing);
  });

  testWidgets("the header says what the running request has cost, once it "
      "has a figure", (tester) async {
    final t = await pumpThinking(
      tester,
      blocks: [userBlock("1", "Look at my notes")],
    );
    const cost = CostView(
      credits: "89 credits",
      searches: 1,
      searchCredits: "75",
      modelCredits: "14",
    );
    final since = DateTime.now()
        .subtract(const Duration(hours: 2))
        .millisecondsSinceEpoch;
    Future<void> show({CostView? cost, int? since}) async {
      t.apply(
        ChatUpdate(
          chat: chatIn(RunView.tool, cost: cost, since: since),
        ),
      );
      await tester.pump();
    }

    await show();
    expect(inHeader(find.text("Working")), findsOne);
    await show(cost: cost);
    expect(inHeader(find.text("Working · about 89 credits")), findsOne);
    await show(cost: cost, since: since);
    expect(
      inHeader(
        find.textContaining(RegExp(r"^Working · 2 h.* · about 89 credits$")),
      ),
      findsOne,
    );
  });

  test("the quiet changes no other run's status", () {
    final home = cloudIn(online).first;
    for (final run in RunView.values.where((run) => run != RunView.thinking)) {
      expect(
        runStatus(chatIn(run, quiet: true), home),
        runStatus(chatIn(run), home),
        reason: "$run",
      );
    }
  });
}
