// Three or more calls in a row that did the same thing, as the core says of
// each, show as one line, a stack, with the thoughts between them: closed
// until the user opens it, kept by its first call's key as the run grows.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        Block,
        BlocksUpdate,
        EffectBlockContent,
        FileOutputPart,
        OutputPart,
        ParagraphMdBlock,
        ReasoningBlockContent,
        RunView,
        TextInline,
        TextOutputPart,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxIcons;
import 'package:lexe_bot/widget/blocks.dart' show ToolCallCard, foldRepeats;

import 'block_list_test.dart' show atTop, landAt, markOf, pumpList, tops;
import 'fixtures.dart';

/// Call `key`, which took `action` to `detail`, in `status`, giving back
/// `output`, and if a command that exited non-zero, `exitCode`. As the core
/// says, only one that finished, with text alone, may fold with others that
/// did the same: one that failed only with others that failed.
Block call(
  String key,
  String detail, {
  String action = "Added an event",
  ToolStatus status = ToolStatus.done,
  int? exitCode,
  List<OutputPart> output = const [TextOutputPart(text: "Added.")],
}) {
  final failed = status == ToolStatus.failed;
  final quiet =
      (status == ToolStatus.done || failed) &&
      output.every((part) => part is TextOutputPart);
  return Block(
    key: key,
    at: 2,
    content: ToolCallBlockContent(
      node: "n-$key",
      name: "create_event",
      title: ToolTitle(action: action, detail: detail),
      repeats: quiet ? "${failed ? "\n" : ""}$action" : null,
      input: '{"title": "$detail"}',
      status: status,
      exitCode: exitCode,
      output: output,
      effects: [],
      watch: false,
    ),
  );
}

/// Call `key`, which failed to ask `question`, as a model may again and
/// again.
Block asked(String key, String question) => call(
  key,
  question,
  action: "Asking",
  status: ToolStatus.failed,
  output: const [TextOutputPart(text: "Give 2 to 6 options.")],
);

/// Call `key`, a command that exited with `code`.
Block tested(String key, int code) => call(
  key,
  "npm test",
  action: "Ran",
  status: ToolStatus.failed,
  exitCode: code,
  output: [TextOutputPart(text: "1 failing\n\nCommand exited with code $code")],
);

/// A thought, `key`.
Block thought(String key) => Block(
  key: key,
  at: 2,
  content: ReasoningBlockContent(
    node: "n-$key",
    markdown: [
      ParagraphMdBlock(inlines: [TextInline(text: "Which day?")]),
    ],
    streaming: false,
  ),
);

/// Each row of `blocks`, as its blocks' keys.
List<List<String>> rowsOf(List<Block> blocks) => [
  for (final row in foldRepeats([for (final block in blocks) block.content]))
    [for (final block in blocks.sublist(row.start, row.end)) block.key],
];

/// A run of four calls, the third after a thought, under a message.
final run = [
  userBlock("u0", "Plan my week."),
  call("a", "Standup"),
  call("b", "Standup"),
  thought("t"),
  call("c", "Lunch"),
  call("d", "Standup"),
];

final stack = find.byKey(const ValueKey("a-stack"));

/// The stack's line, by its count.
Finder times(int count) =>
    find.textContaining("$count times", findRichText: true);

void main() {
  group("foldRepeats", () {
    test("leaves two calls that did the same thing, and folds three", () {
      final [a, b, c] = [for (final key in "abc".split("")) call(key, key)];
      expect(rowsOf([a, b]), [
        ["a"],
        ["b"],
      ]);
      expect(rowsOf([a, b, c]), [
        ["a", "b", "c"],
      ]);
    });

    for (final (what, end) in [
      ("a different action", call("x", "Lunch", action: "Moved an event")),
      ("a failure", call("x", "Lunch", status: ToolStatus.failed)),
      (
        "a file",
        call(
          "x",
          "Lunch",
          output: const [
            FileOutputPart(
              file: AttachmentView(
                hash: "h",
                name: "lunch.ics",
                mediaType: "text/calendar",
                size: 300,
              ),
            ),
          ],
        ),
      ),
      ("a reply", replyBlock("x", "Done.")),
      (
        "an effect",
        const Block(
          key: "x",
          at: 2,
          content: EffectBlockContent(
            node: "n-x",
            what: "Sent an email",
            detail: "{}",
          ),
        ),
      ),
    ]) {
      test("ends a run at $what", () {
        final calls = [for (final key in "abcdef".split("")) call(key, key)];
        expect(rowsOf([...calls.sublist(0, 3), end, ...calls.sublist(3)]), [
          ["a", "b", "c"],
          ["x"],
          ["d", "e", "f"],
        ]);
        expect(rowsOf([...calls.sublist(0, 2), end, calls[2]]), [
          ["a"],
          ["b"],
          ["x"],
          ["c"],
        ]);
      });
    }

    test("folds calls that failed only with each other", () {
      final [a, b] = [for (final key in "ab".split("")) asked(key, key)];
      final [c, d] = [
        for (final key in "cd".split("")) call(key, key, action: "Asking"),
      ];
      expect(rowsOf([a, b, c, d]), [
        ["a"],
        ["b"],
        ["c"],
        ["d"],
      ]);
      expect(rowsOf([a, b, asked("e", "e")]), [
        ["a", "b", "e"],
      ]);
    });

    test("takes in the thoughts between a run's calls, not those before or "
        "after, and counts only its calls", () {
      expect(
        rowsOf([
          thought("t0"),
          call("a", "a"),
          thought("t1"),
          call("b", "b"),
          call("c", "c"),
          thought("t2"),
        ]),
        [
          ["t0"],
          ["a", "t1", "b", "c"],
          ["t2"],
        ],
      );
      expect(rowsOf([call("a", "a"), thought("t"), call("b", "b")]), [
        ["a"],
        ["t"],
        ["b"],
      ]);
    });
  });

  group("a stack", () {
    /// The list of `blocks`, whose turn runs on, so that its stack, the
    /// turn's newest step, keeps a row of its own.
    Future<TestStore> pumpRunning(WidgetTester tester, List<Block> blocks) =>
        pumpList(tester, blocks: blocks, run: RunView.thinking);

    testWidgets("shows a run as one line, closed: the call's icon, what "
        "they did, what each did it to, once each, and how many times", (
      tester,
    ) async {
      await pumpRunning(tester, run);
      for (final text in ["Added an event  Standup, Lunch", " · 4 times"]) {
        expect(
          find.descendant(
            of: stack,
            matching: find.text(text, findRichText: true),
          ),
          findsOne,
        );
      }
      expect(
        find.descendant(of: stack, matching: find.byIcon(LxIcons.tool)),
        findsOne,
      );
      expect(find.byType(ToolCallCard), findsNothing);
    });

    testWidgets("of calls that went well shows no status", (tester) async {
      await pumpRunning(tester, run);
      expect(find.text("Failed"), findsNothing);
      expect(find.textContaining("Exit"), findsNothing);
    });

    testWidgets("of calls that failed says so as a failed call's card does, "
        "but not why, to a screen reader too", (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpRunning(tester, [
        userBlock("u0", "Which size should I get?"),
        asked("a", "Which size?"),
        asked("b", "What size?"),
        thought("t"),
        asked("c", "Which size?"),
        asked("d", "Your size?"),
      ]);
      expect(
        find.descendant(of: stack, matching: find.text(" · 4 times")),
        findsOne,
      );
      expect(
        find.text(
          "Asking  Which size?, What size?, Your size?",
          findRichText: true,
        ),
        findsOne,
      );
      expect(
        find.descendant(of: stack, matching: find.text("Failed")),
        findsOne,
      );
      expect(find.text("Give 2 to 6 options."), findsNothing);
      expect(find.bySemanticsLabel("Asking, 4 times, failed"), findsOne);
      semantics.dispose();

      // Each card says why.
      await tester.tap(find.text(" · 4 times"));
      await tester.pumpAndSettle();
      expect(find.text("Failed"), findsNWidgets(5));
      expect(find.text("Give 2 to 6 options."), findsNWidgets(4));
    });

    testWidgets("of commands that failed shows their exit status if each "
        "exited with the same, else \"Failed\"", (tester) async {
      final t = await pumpRunning(tester, [
        userBlock("u0", "Run the tests."),
        for (final key in "abc".split("")) tested(key, 2),
      ]);
      expect(
        find.descendant(of: stack, matching: find.text("Exit 2")),
        findsOne,
      );

      t.apply(BlocksUpdate(chat: "a", blocks: [tested("b", 1)]));
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: stack, matching: find.text("Failed")),
        findsOne,
      );
      expect(find.text("Exit 2"), findsNothing);
    });

    testWidgets("says how many times, and whether it is open, to a screen "
        "reader", (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpRunning(tester, run);
      final header = find.bySemanticsLabel("Added an event, 4 times");
      expect(
        tester.getSemantics(header),
        isSemantics(
          isButton: true,
          hasExpandedState: true,
          isExpanded: false,
          hasTapAction: true,
        ),
      );
      await tester.tap(header);
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(header),
        isSemantics(hasExpandedState: true, isExpanded: true),
      );
      semantics.dispose();
    });

    testWidgets("opens to show each line as it shows outside a stack, the "
        "thought too, each opening as it does there", (tester) async {
      await pumpRunning(tester, run);
      await tester.tap(times(4));
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallCard), findsNWidgets(4));
      expect(find.text("Reasoning"), findsOne);

      expect(find.text("Added."), findsNothing);
      await tester.tap(find.byType(ToolCallCard).at(2));
      await tester.pumpAndSettle();
      expect(find.text("Added."), findsOne);
    });

    testWidgets("keeps its key, and stays open, as the run grows", (
      tester,
    ) async {
      final t = await pumpRunning(tester, run);
      await tester.tap(times(4));
      await tester.pumpAndSettle();

      t.apply(
        BlocksUpdate(
          chat: "a",
          keys: [...t.store.blocks.keys, "e"],
          blocks: [call("e", "Lunch")],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.descendant(of: stack, matching: times(5)), findsOne);
      expect(find.byType(ToolCallCard), findsNWidgets(5));
    });

    testWidgets("holds its line still as it opens and closes at the list's "
        "end", (tester) async {
      await pumpRunning(tester, [
        for (var i = 0; i < 30; i++) userBlock("u$i", "Message $i"),
        ...run.sublist(1),
      ]);
      final (top, _) = tops(tester, "a-stack");
      // It opens, then closes.
      for (var press = 0; press < 2; press++) {
        await tester.tap(times(4));
        for (var frame = 0; frame < 12; frame++) {
          await tester.pump(const Duration(milliseconds: 16));
          expect(tops(tester, "a-stack").$1, closeTo(top, 0.5));
        }
      }
    });

    testWidgets("opens, in its finished turn's steps, as a search hit goes "
        "to a block in it", (tester) async {
      final t = await pumpList(
        tester,
        blocks: [
          for (var i = 0; i < 30; i++) userBlock("u$i", "Message $i"),
          ...run.sublist(1),
          for (var i = 30; i < 60; i++) userBlock("u$i", "Message $i"),
        ],
      );
      t.store.openChat("a", at: "c");
      await landAt(tester, "a-steps", was: "u59");
      expect(markOf(tester, "a-steps"), 1.0);
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallCard), findsNWidgets(4));
      expect(atTop(tester, "a-steps"), isTrue);
    });
  });
}
