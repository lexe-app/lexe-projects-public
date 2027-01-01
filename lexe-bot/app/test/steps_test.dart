// A finished turn's calls, with the thoughts among them, show as one line
// above its reply or its end, "3 steps, 1 failed", closed until the user
// opens it; a running turn's do from its fourth, but the newest. An effect,
// an earlier reply and a call that waits for the user stay out. A finished
// turn's line says what its request cost, which a call logged later raises
// in place, and which a turn with no steps says under its last reply.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalBlockContent,
        AskedApprovalState,
        Block,
        BlockContent,
        BlocksUpdate,
        CostView,
        CutTurnOutcome,
        EffectBlockContent,
        PendingSendBlockContent,
        RunView,
        StepsTurnOutcome,
        StoppedTurnOutcome,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        TurnEndBlockContent,
        TurnOutcome;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart'
    show
        BlockRow,
        ListRow,
        StepsRow,
        StepsView,
        ToolCallCard,
        foldRepeats,
        foldSteps,
        replyCosts;

import 'block_list_test.dart' show atTop, landAt, markOf, pumpList;
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;
import 'readable_text.dart' show expectReadableText;
import 'stack_test.dart' show call, thought;

/// A call that read `page`, done or failed, which folds with no other.
Block read(String key, String page, {ToolStatus status = ToolStatus.done}) =>
    call(key, page, action: "Read a page", status: status);

/// A call that did a thing of its own, which stacks with no other.
Block step(String key) => call(key, key, action: "Ran $key");

/// A turn's end, at the step limit unless `outcome` says otherwise.
Block end(
  String key, [
  TurnOutcome outcome = const StepsTurnOutcome(steps: 200),
]) => Block(
  key: key,
  at: 3,
  content: TurnEndBlockContent(outcome: outcome),
);

/// A message on its way, which a client sent to go on from a turn cut off.
const goingOn = Block(
  key: "send",
  content: PendingSendBlockContent(
    text: "Continue",
    inlines: [],
    attachments: [],
    continues: true,
  ),
);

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
          message: 0,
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
            state: AskedApprovalState(signed: false),
            always: false,
            callsConnector: false,
            showsInput: false,
            alwaysAsks: false,
          ),
        ),
        read("b", "b"),
        replyBlock("r2", "Sent."),
      ];
      expect(rowsOf(blocks), ["u", "r1", "w", "p", "a-steps", "r2"]);
    });

    test("leaves a turn that only thought", () {
      expect(
        rowsOf([userBlock("u", "Go"), thought("t"), replyBlock("r", "Done.")]),
        ["u", "t", "r"],
      );
    });

    test("folds the turns before a running one", () {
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
    });

    // The web's blocks.test.ts holds the same cases, in the same order.

    test("folds a turn that ended at the limit with no reply", () {
      final blocks = [
        userBlock("u", "Go"),
        thought("t1"),
        read("a", "a"),
        thought("t2"),
        read("b", "b", status: ToolStatus.failed),
        end("e"),
      ];
      expect(rowsOf(blocks), ["u", "t1-steps", "e"]);
      final contents = [for (final block in blocks) block.content];
      final [_, fold, _] = foldSteps(
        contents,
        foldRepeats(contents),
        running: false,
      );
      expect(
        fold,
        const StepsRow(
          rows: [
            BlockRow(1, 2),
            BlockRow(2, 3),
            BlockRow(3, 4),
            BlockRow(4, 5),
          ],
          calls: 2,
          failed: 1,
          message: 0,
        ),
      );
    });

    test("folds a turn stopped after a reply and more calls", () {
      final blocks = [
        userBlock("u", "Go"),
        step("a"),
        replyBlock("r", "On it."),
        step("b"),
        step("c"),
        end("e", const StoppedTurnOutcome()),
      ];
      expect(rowsOf(blocks), ["u", "r", "a-steps", "e"]);
    });

    test("folds all but a running turn's newest step from its fourth", () {
      List<Block> calls(int n) => [
        userBlock("u", "Go"),
        for (var i = 0; i < n; i++) step("c$i"),
      ];
      expect(rowsOf(calls(3), running: true), ["u", "c0", "c1", "c2"]);
      expect(rowsOf(calls(4), running: true), ["u", "c0-steps", "c3"]);
      expect(rowsOf(calls(5), running: true), ["u", "c0-steps", "c4"]);
      final contents = [for (final block in calls(4)) block.content];
      final [_, fold, _] = foldSteps(
        contents,
        foldRepeats(contents),
        running: true,
      );
      expect(
        fold,
        const StepsRow(
          rows: [BlockRow(1, 2), BlockRow(2, 3), BlockRow(3, 4)],
          calls: 3,
          failed: 0,
        ),
      );
    });

    test("keeps a fold's key from running to finished", () {
      final blocks = [
        userBlock("u", "Go"),
        thought("t"),
        for (final key in ["a", "b", "c", "d"]) step(key),
      ];
      expect(rowsOf(blocks, running: true), ["u", "t-steps", "d"]);
      expect(rowsOf([...blocks, replyBlock("r", "Done.")]), [
        "u",
        "t-steps",
        "r",
      ]);
    });

    test("keeps a waiting call out of a running turn's steps", () {
      final blocks = [
        userBlock("u", "Go"),
        for (final key in ["a", "b", "c", "d"]) step(key),
        read("w", "w", status: ToolStatus.waiting),
      ];
      expect(rowsOf(blocks, running: true), ["u", "a-steps", "d", "w"]);
    });

    test("gives a finished turn's steps the message of its request", () {
      final calls = [
        for (final key in ["a", "b", "c", "d"]) step(key),
      ];
      StepsRow stepsOf(List<Block> blocks) {
        final contents = [for (final block in blocks) block.content];
        return foldSteps(
          contents,
          foldRepeats(contents),
          running: true,
        ).whereType<StepsRow>().first;
      }

      final blocks = [
        userBlock("u1", "Go"),
        ...calls,
        replyBlock("r", "Done."),
        userBlock("u2", "Again"),
      ];
      expect(stepsOf(blocks).message, 0);
      // A running turn's figure is its run's, not its steps'.
      expect(stepsOf([userBlock("u", "Go"), ...calls]).message, isNull);
    });
  });

  group("before a message on its way, while the chat runs,", () {
    const cut = CutTurnOutcome();

    /// The rows of `blocks`, and what [replyCosts] makes of them.
    (List<ListRow>, Map<int, int>) shownOf(List<Block> blocks) {
      final contents = [for (final block in blocks) block.content];
      final rows = foldSteps(contents, foldRepeats(contents), running: true);
      return (rows, replyCosts(contents, rows));
    }

    for (final keys in [
      ["a"],
      ["a", "b", "c", "d"],
    ]) {
      test("a turn cut off with ${keys.length} calls stays folded, with its "
          "cost", () {
        final blocks = [
          userBlock("u", "Go"),
          for (final key in keys) step(key),
          thought("t"),
          end("e", cut),
          goingOn,
        ];
        expect(rowsOf(blocks, running: true), ["u", "a-steps", "e", "send"]);
        final (rows, costs) = shownOf(blocks);
        final fold = rows.whereType<StepsRow>().single;
        expect(fold.calls, keys.length);
        expect(fold.message, 0);
        expect(costs, isEmpty);
      });
    }

    test("a turn cut off with no calls keeps its cost under its reply, or "
        "with its note", () {
      final (_, replied) = shownOf([
        userBlock("u", "Go"),
        thought("t"),
        replyBlock("r", "On it"),
        end("e", cut),
        goingOn,
      ]);
      expect(replied, {2: 0});
      final (_, thoughtOnly) = shownOf([
        userBlock("u", "Go"),
        thought("t"),
        end("e", cut),
        goingOn,
      ]);
      expect(thoughtOnly, {2: 0});
    });

    test("a turn with no end still runs", () {
      final few = [userBlock("u", "Go"), step("a"), goingOn];
      expect(rowsOf(few, running: true), ["u", "a", "send"]);
      final many = [
        userBlock("u", "Go"),
        for (final key in ["a", "b", "c", "d"]) step(key),
        goingOn,
      ];
      expect(rowsOf(many, running: true), ["u", "a-steps", "d", "send"]);
      final (rows, _) = shownOf(many);
      expect(rows.whereType<StepsRow>().single.message, isNull);
    });
  });

  test("replyCosts gives a request's message to its last reply, unless steps "
      "show what it cost", () {
    final blocks = [
      userBlock("u1", "1"),
      thought("t"),
      replyBlock("r1", "1"),
      userBlock("u2", "2"),
      read("a", "a"),
      replyBlock("r2", "2"),
      userBlock("u3", "3"),
      replyBlock("r3", "3"),
      replyBlock("r4", "4"),
    ];
    final contents = [for (final block in blocks) block.content];
    final rows = foldSteps(contents, foldRepeats(contents), running: false);
    expect(replyCosts(contents, rows), {2: 0, 8: 6});
  });

  test("replyCosts gives the message of a turn cut off with no reply or "
      "steps to its note", () {
    const cut = CutTurnOutcome();
    final blocks = [
      userBlock("u1", "1"),
      thought("t1"),
      end("e1", cut),
      userBlock("u2", "Continue", continues: true),
      replyBlock("r2", "2"),
      end("e2", cut),
      userBlock("u3", "3"),
      read("a", "a"),
      thought("t3"),
      end("e3", cut),
      userBlock("u4", "4"),
      thought("t4"),
      end("e4"),
    ];
    final contents = [for (final block in blocks) block.content];
    final rows = foldSteps(contents, foldRepeats(contents), running: false);
    expect(replyCosts(contents, rows), {2: 0, 4: 3});
  });

  group("a turn's steps", () {
    testWidgets(
      "the steps and each search have a 44-point tap target",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final searches = ["Lisbon gardens", "Lisbon museums"];
        await pumpList(
          tester,
          blocks: [
            userBlock("u", "Plan three days in Lisbon"),
            for (final (i, query) in searches.indexed)
              Block(
                key: "s$i",
                at: 2,
                content: ToolCallBlockContent(
                  node: "s$i",
                  name: "web_search",
                  title: ToolTitle(action: "Searched the web", detail: query),
                  input: '{"query":"$query"}',
                  status: ToolStatus.done,
                  output: [],
                  effects: [],
                  watch: false,
                ),
              ),
            replyBlock("r", "Day one…"),
          ],
        );
        Finder target(String label) => find
            .ancestor(
              of: find.textContaining(label, findRichText: true),
              matching: find.byType(InkWell),
            )
            .first;
        final summary = target("2 steps");
        final closed = tester.getRect(summary);
        expect(closed.height, greaterThanOrEqualTo(44));
        await tester.tapAt(Offset(closed.center.dx, closed.bottom - 1));
        await tester.pumpAndSettle();
        expect(tester.getSize(summary).height, greaterThanOrEqualTo(44));
        for (final query in searches) {
          expect(
            tester.getSize(target(query)).height,
            greaterThanOrEqualTo(44),
          );
        }
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );

    testWidgets(
      "each tappable file call is at least 44 points high",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        await pumpList(
          tester,
          blocks: [
            userBlock("u", "Summarize these files"),
            read("a", "garden.md"),
            read("b", "notes.md"),
            replyBlock("r", "Both files mention plants."),
          ],
        );
        await tester.tap(find.text("2 steps"));
        await tester.pumpAndSettle();
        final calls = find.descendant(
          of: find.byType(ToolCallCard),
          matching: find.byType(InkWell),
        );
        expect(calls, findsNWidgets(2));
        for (var i = 0; i < 2; i++) {
          expect(tester.getSize(calls.at(i)).height, greaterThanOrEqualTo(44));
        }
      },
      variant: const TargetPlatformVariant({TargetPlatform.iOS}),
    );

    testWidgets("show as one closed line above the reply, the effect out", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpList(tester, blocks: turn);
      expect(find.text("3 steps, 1 failed"), findsOne);
      expect(find.byType(ToolCallCard), findsNothing);
      expect(find.textContaining("Sent an email to sam@example.com"), findsOne);
      final line = tester.getTopLeft(find.text("3 steps, 1 failed")).dy;
      final effectAt = tester
          .getTopLeft(find.textContaining("Sent an email to sam@example.com"))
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

    for (final theme in [LxTheme.light(), LxTheme.dark()]) {
      testWidgets(
        "open to each call as it shows outside in ${theme.brightness.name}",
        (tester) async {
          await pumpList(tester, blocks: turn, theme: theme);
          expect(find.text("Day one…"), findsOne);
          expectReadableText(tester);
          await tester.tap(find.text("3 steps, 1 failed"));
          await tester.pumpAndSettle();
          expect(find.byType(ToolCallCard), findsNWidgets(3));
          expect(find.text("Failed"), findsOne);
          expectReadableText(tester);
        },
      );
    }

    testWidgets("say what the request cost, and open to its split first", (
      tester,
    ) async {
      final t = await pumpList(
        tester,
        blocks: [
          userBlock("u", "Plan three days in Lisbon", cost: researchCost),
          ...turn.sublist(1),
        ],
      );
      const line = "3 steps, 1 failed";
      expect(find.text(line), findsOne);
      expect(find.text("about 167 credits"), findsNothing);

      await tester.tap(find.text(line));
      await tester.pumpAndSettle();
      final split = find.text("150 credits for searches and 17 for the model.");
      expect(split, findsOne);
      expect(find.textContaining("167 credits"), findsOne);
      // Under the summary's text, and nearer to it than to the steps.
      final summary = tester.getRect(find.text(line));
      final at = tester.getRect(
        find.text("About 167 credits, including 2 web searches."),
      );
      final firstCall = tester.getRect(find.byType(ToolCallCard).first);
      expect(summary.bottom < at.top && at.bottom < firstCall.top, isTrue);
      expect(at.left, summary.left);

      // A call logged after the turn, as its title's, raises the figure
      // and its split in place.
      const raised = CostView(
        credits: "170 credits",
        searches: 2,
        searchCredits: "150",
        modelCredits: "20",
      );
      final message = userBlock("u", "Plan three days in Lisbon", cost: raised);
      t.apply(BlocksUpdate(chat: "a", blocks: [message]));
      await tester.pumpAndSettle();
      expect(find.text("3 steps, 1 failed"), findsOne);
      expect(
        find.text("150 credits for searches and 20 for the model."),
        findsOne,
      );
    });

    testWidgets("open to the estimate and steps where the request made no web "
        "search", (tester) async {
      const cost = CostView(
        credits: "25 credits",
        searches: 0,
        searchCredits: "0",
        modelCredits: "25",
      );
      await pumpList(
        tester,
        blocks: [
          userBlock("u", "Plan three days in Lisbon", cost: cost),
          ...turn.sublist(1),
        ],
      );
      const line = "3 steps, 1 failed";
      await tester.tap(find.text(line));
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallCard), findsNWidgets(3));
      expect(find.text(line), findsOne);
      expect(find.textContaining("25"), findsOne);
      expect(find.textContaining("for the model"), findsNothing);
      expect(find.text("About 25 credits."), findsOne);
    });

    testWidgets("say one web search as such, and group a count's "
        "thousands", (tester) async {
      const one = CostView(
        credits: "92 credits",
        searches: 1,
        searchCredits: "75",
        modelCredits: "17",
      );
      final t = await pumpList(
        tester,
        blocks: [
          userBlock("u", "Plan three days in Lisbon", cost: one),
          ...turn.sublist(1),
        ],
      );
      await tester.tap(find.text("3 steps, 1 failed"));
      await tester.pumpAndSettle();
      expect(find.text("About 92 credits, including 1 web search."), findsOne);

      const many = CostView(
        credits: "90,017 credits",
        searches: 1200,
        searchCredits: "90,000",
        modelCredits: "17",
      );
      final message = userBlock("u", "Plan three days in Lisbon", cost: many);
      t.apply(BlocksUpdate(chat: "a", blocks: [message]));
      await tester.pumpAndSettle();
      expect(
        find.text("About 90,017 credits, including 1,200 web searches."),
        findsOne,
      );
    });

    testWidgets("say what a turn cut off cost, and its note doesn't", (
      tester,
    ) async {
      await pumpList(
        tester,
        blocks: [
          userBlock("u", "Go", cost: researchCost),
          read("a", "a"),
          thought("t"),
          end("end", const CutTurnOutcome()),
        ],
      );
      expect(find.text("1 step"), findsOne);
      expect(find.textContaining("167 credits"), findsNothing);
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

    testWidgets("show one by one while the running turn has three", (
      tester,
    ) async {
      await pumpList(tester, blocks: turn, run: RunView.thinking);
      expect(steps, findsNothing);
      expect(find.byType(ToolCallCard), findsNWidgets(3));
    });

    testWidgets("fold but the newest once the running turn has four", (
      tester,
    ) async {
      await pumpList(
        tester,
        blocks: [...turn.sublist(0, 5), read("d", "lisbonlux.example")],
        run: RunView.thinking,
      );
      expect(find.text("3 steps, 1 failed"), findsOne);
      expect(find.byType(ToolCallCard), findsOne);
    });

    testWidgets("keep an opened row's state as the turn ends", (tester) async {
      final blocks = [
        userBlock("u", "Plan three days in Lisbon", cost: researchCost),
        ...turn.sublist(1, 5),
        read("d", "lisbonlux.example"),
      ];
      final t = await pumpList(tester, blocks: blocks, run: RunView.thinking);
      await tester.tap(find.text("3 steps, 1 failed"));
      await tester.pumpAndSettle();
      // The first step's card, in the steps while the turn runs and after.
      final card = find.descendant(
        of: find.byType(StepsView),
        matching: find.byType(ToolCallCard),
      );
      State<StatefulWidget> first() => tester.state(
        find
            .descendant(
              of: card.first,
              matching: find.byWidgetPredicate((w) => w is StatefulWidget),
            )
            .first,
      );
      final opened = first();

      // A message after the turn ends it, and its steps take the newest
      // call and the request's figure.
      final next = userBlock("u2", "And Porto?");
      t.apply(
        BlocksUpdate(
          chat: "a",
          blocks: [next],
          keys: [
            for (final block in [...blocks, next]) block.key,
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text("4 steps, 1 failed"), findsOne);
      expect(find.byType(ToolCallCard), findsNWidgets(4));
      expect(first(), same(opened));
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
