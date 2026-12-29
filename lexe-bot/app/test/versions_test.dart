// A turn's versions show once: under its last reply, or, in a turn with
// none, by its end's notice or under its last call, or under its thought
// when that is all it shows.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        Branches,
        FailedTurnOutcome,
        ParagraphMdBlock,
        ReasoningBlockContent,
        RunView,
        StoppedTurnOutcome,
        TextInline,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        TurnEndBlockContent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart'
    show AssistantMessage, BlockActions, BranchSwitcher, ToolCallCard;

import 'fixtures.dart';

const versions = Branches(index: 1, count: 2, previous: "node-old");

/// Shows chat `a` of `blocks`.
Future<void> pumpBlocks(WidgetTester tester, List<Block> blocks) async {
  final t = TestStore()..signIn();
  t.openChat(blocks);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: BlockListView(
          blocks: t.store.blocks,
          jump: t.store.jump,
          actions: BlockActions(
            dispatch: t.store.dispatch,
            send: (_) {},
            goOn: () {},
            picture: t.store.picture,
            attached: t.store.attached,
            report: t.store.reportReply,
            blocks: t.store.blocks,
            models: t.store.models,
            homes: t.store.homes,
            settings: t.store.settings,
            modelName: t.store.modelName,
            chat: "a",
            run: RunView.idle,
            onEdit: (_) {},
            onCredits: () {},
            onMemory: () {},
            onAbout: () {},
            onFile: (_, {folder = false}) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
}

Block call(String key, {Branches? branches}) => Block(
  key: key,
  at: 2,
  content: ToolCallBlockContent(
    node: "node-$key",
    name: "shell",
    title: const ToolTitle(action: "Ran", detail: "ls ~/notes"),
    input: "{}",
    status: ToolStatus.done,
    output: const [],
    branches: branches,
    effects: const [],
    watch: false,
  ),
);

/// A reply of `text`, with [versions].
Block answer(String key, String text, {bool streaming = false}) => Block(
  key: key,
  at: streaming ? null : 2,
  content: AssistantBlockContent(
    node: "node-$key",
    markdown: [
      ParagraphMdBlock(inlines: [TextInline(text: text)]),
    ],
    streaming: streaming,
    model: "",
    branches: versions,
  ),
);

/// The one switcher shown, which must be within a widget of type `T`.
void expectVersionsIn<T>(WidgetTester tester) {
  final switcher = find.byType(BranchSwitcher);
  expect(switcher, findsOne);
  expect(find.ancestor(of: switcher, matching: find.byType(T)), findsOne);
  expect(find.text("2 / 2"), findsOne);
}

void main() {
  testWidgets("a turn's versions show under its final answer", (tester) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      const Block(
        key: "r-reasoning",
        at: 2,
        content: ReasoningBlockContent(
          node: "node-r",
          markdown: [],
          streaming: false,
        ),
      ),
      replyBlock("r", "Let me look."),
      call("c"),
      answer("final", "Two notes."),
    ]);
    expectVersionsIn<AssistantMessage>(tester);
    final last = find.ancestor(
      of: find.byType(BranchSwitcher),
      matching: find.byType(AssistantMessage),
    );
    expect(tester.widget<AssistantMessage>(last).blockKey, "final");
  });

  testWidgets("a streaming answer shows its versions", (tester) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      call("c"),
      answer("final", "Two", streaming: true),
    ]);
    expectVersionsIn<AssistantMessage>(tester);
  });

  testWidgets("a turn with no reply shows them by its end's notice, under "
      "its steps", (tester) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      call("c1"),
      call("c2"),
      const Block(
        key: "end",
        at: null,
        content: TurnEndBlockContent(
          outcome: StoppedTurnOutcome(),
          branches: versions,
        ),
      ),
    ]);
    expect(find.text("2 steps"), findsOne);
    expect(find.text("Stopped"), findsOne);
    expect(find.byType(BranchSwitcher), findsOne);
    expect(find.text("2 / 2"), findsOne);
  });

  testWidgets("a turn with neither reply nor notice shows them under its "
      "last call, once its steps open", (tester) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      call("c1"),
      call("c2", branches: versions),
    ]);
    expect(find.byType(BranchSwitcher), findsNothing);
    await tester.tap(find.text("2 steps"));
    await tester.pumpAndSettle();
    expectVersionsIn<ToolCallCard>(tester);
  });

  testWidgets("a turn that wrote nothing shows them by its notice", (
    tester,
  ) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      const Block(
        key: "end",
        at: null,
        content: TurnEndBlockContent(
          outcome: FailedTurnOutcome(message: "The model is down."),
          branches: versions,
        ),
      ),
    ]);
    expect(find.byType(BranchSwitcher), findsOne);
    expect(find.text("2 / 2"), findsOne);
    expect(find.text("Try again"), findsOne);
  });

  testWidgets("a turn that shows only a thought shows them under it", (
    tester,
  ) async {
    await pumpBlocks(tester, [
      userBlock("u", "Look at my notes"),
      const Block(
        key: "r-reasoning",
        at: 2,
        content: ReasoningBlockContent(
          node: "node-r",
          markdown: [],
          streaming: false,
          branches: versions,
        ),
      ),
    ]);
    expect(find.byType(BranchSwitcher), findsOne);
    expect(find.text("2 / 2"), findsOne);
    expect(find.byTooltip("Previous version"), findsOne);
  });
}
