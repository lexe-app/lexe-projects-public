// A finished turn's calls, with the thoughts among them, show as one line
// above its reply, "3 steps, 1 failed", closed until the user opens it. An
// effect, an earlier reply and a call that waits for the user stay out.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalBlockContent,
        AskedApprovalState,
        Block,
        BlockContent,
        EffectBlockContent,
        RunView,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/widget/blocks.dart'
    show BlockRow, StepsRow, ToolCallCard, foldRepeats, foldSteps;

import 'block_list_test.dart' show atTop, landAt, markOf, pumpList;
import 'fixtures.dart';
import 'stack_test.dart' show call, thought;

/// A call that read `page`, done or failed, which folds with no other.
Block read(String key, String page, {ToolStatus status = ToolStatus.done}) =>
    call(key, page, action: "Read a page", status: status);

const effect = Block(
  key: "e",
  at: 2,
  content: EffectBlockContent(
    node: "n-e",
    what: "Sent an email to sam@example.com",
    detail: "{}",
  ),
);

/// Three pages read, one refused, an email sent, and the plan.
final turn = [
  userBlock("u", "Plan three days in Lisbon"),
  read("a", "visitlisbon.example"),
  read("b", "booking.example", status: ToolStatus.failed),
  effect,
  read("c", "timeout.example"),
  replyBlock("r", "Day one…"),
];

/// Each row of `blocks`, folded as a finished turn's, or a running one's:
/// a block's key, a stack's first key with `-stack`, or a turn's steps' with
/// `-steps`.
List<String> rowsOf(List<Block> blocks, {bool running = false}) {
  final contents = <BlockContent>[for (final block in blocks) block.content];
  return [
    for (final row in foldSteps(
      contents,
      foldRepeats(contents),
      running: running,
    ))
      switch (row) {
        BlockRow(:final start, :final end) when end - start == 1 =>
          blocks[start].key,
        BlockRow(:final start) => "${blocks[start].key}-stack",
        StepsRow(:final rows) => "${blocks[rows.first.start].key}-steps",
      },
  ];
}

final steps = find.byKey(const ValueKey("a-steps"));

void main() {
  group("foldSteps", () {
    test("folds a finished turn's calls and thoughts above its reply, "
        "counting its calls and those that failed", () {
      expect(rowsOf(turn), ["u", "e", "a-steps", "r"]);
      final contents = [for (final block in turn) block.content];
      final [_, _, fold, _] = foldSteps(
        contents,
        foldRepeats(contents),
        running: false,
      );
      expect(
        fold,
        const StepsRow(
          rows: [BlockRow(1, 2), BlockRow(2, 3), BlockRow(4, 5)],
          calls: 3,
          failed: 1,
        ),
      );
    });

    test("folds a stack as its calls, and thoughts", () {
      final blocks = [
        userBlock("u", "Plan my week."),
        thought("t"),
        call("a", "Standup"),
        call("b", "Standup"),
        call("c", "Lunch"),
        replyBlock("r", "Done."),
      ];
      expect(rowsOf(blocks), ["u", "t-steps", "r"]);
    });

    test("keeps an earlier reply and a waiting call out", () {
      final blocks = [
        userBlock("u", "Email Sam"),
        replyBlock("r1", "Looking."),
        read("a", "a"),
        read("w", "w", status: ToolStatus.waiting),
        const Block(
          key: "p",
          at: 2,
          content: ApprovalBlockContent(
            call: "n-w",
            name: "send_email",
            title: ToolTitle(action: "Send an email"),
            input: "{}",
            preview: [],
            state: AskedApprovalState(signed: false),
          ),
        ),
        read("b", "b"),
        replyBlock("r2", "Sent."),
      ];
      expect(rowsOf(blocks), ["u", "r1", "w", "p", "a-steps", "r2"]);
    });

    test("leaves a turn whose reply hasn't come, or that only thought", () {
      expect(
        rowsOf([
          userBlock("u", "Go"),
          replyBlock("r", "On it."),
          read("a", "a"),
        ]),
        ["u", "r", "a"],
      );
      expect(
        rowsOf([userBlock("u", "Go"), thought("t"), replyBlock("r", "Done.")]),
        ["u", "t", "r"],
      );
    });

    test("leaves the last turn while it runs, and folds those before", () {
      List<Block> one(String n) => [
        userBlock("u$n", "Go"),
        read("a$n", n),
        replyBlock("r$n", "Done."),
      ];
      final blocks = [...one("1"), ...one("2")];
      expect(rowsOf(blocks, running: true), [
        "u1",
        "a1-steps",
        "r1",
        "u2",
        "a2",
        "r2",
      ]);
      expect(rowsOf(blocks), ["u1", "a1-steps", "r1", "u2", "a2-steps", "r2"]);
    });
  });

  group("a turn's steps", () {
    testWidgets("show as one closed line above the reply, the effect out", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpList(tester, blocks: turn);
      expect(find.text("3 steps, 1 failed"), findsOne);
      expect(find.byType(ToolCallCard), findsNothing);
      expect(find.text("Sent an email to sam@example.com"), findsOne);
      final line = tester.getTopLeft(find.text("3 steps, 1 failed")).dy;
      final effectAt = tester
          .getTopLeft(find.text("Sent an email to sam@example.com"))
          .dy;
      final replyAt = tester.getTopLeft(find.text("Day one…")).dy;
      expect(effectAt < line && line < replyAt, isTrue);
      expect(
        tester.getSemantics(find.bySemanticsLabel("3 steps, 1 failed")),
        isSemantics(
          isButton: true,
          hasExpandedState: true,
          isExpanded: false,
          hasTapAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets("open to each call as it shows outside", (tester) async {
      await pumpList(tester, blocks: turn);
      await tester.tap(find.text("3 steps, 1 failed"));
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallCard), findsNWidgets(3));
      expect(find.text("Failed"), findsOne);
    });

    testWidgets("say one step as such", (tester) async {
      await pumpList(
        tester,
        blocks: [
          userBlock("u", "Go"),
          read("a", "a"),
          replyBlock("r", "Done."),
        ],
      );
      expect(find.text("1 step"), findsOne);
    });

    testWidgets("show one by one while the turn runs", (tester) async {
      await pumpList(tester, blocks: turn, run: RunView.thinking);
      expect(steps, findsNothing);
      expect(find.byType(ToolCallCard), findsNWidgets(3));
    });

    testWidgets("open as a search hit goes to a call in them", (tester) async {
      final t = await pumpList(
        tester,
        blocks: [
          for (var i = 0; i < 30; i++) userBlock("x$i", "Message $i"),
          ...turn,
          for (var i = 30; i < 60; i++) userBlock("x$i", "Message $i"),
        ],
      );
      t.store.openChat("a", at: "b");
      await landAt(tester, "a-steps", was: "x59");
      expect(markOf(tester, "a-steps"), 1.0);
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallCard), findsNWidgets(3));
      expect(atTop(tester, "a-steps"), isTrue);
    });
  });
}
