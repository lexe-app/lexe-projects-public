// Frame times of a long chat, several thousand blocks scrolled through, and of
// a long reply that the fake streams to the store through the bindings. Run
// it in a profile build: `just perf-macos`.

import 'dart:math' show Random;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        BlocksUpdate,
        ChatUpdate,
        ChatView,
        CodeInline,
        CodeMdBlock,
        EmphasisInline,
        Inline,
        ListItem,
        ListMdBlock,
        MdBlock,
        ParagraphMdBlock,
        ReadySessionView,
        ReasoningBlockContent,
        RunView,
        SessionUpdate,
        StrongInline,
        TableMdBlock,
        TextInline,
        TextOutputPart,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        UserBlockContent;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;

import '../test/fixtures.dart' show readyAccount;

/// How many turns the long chat has: a user message, reasoning, a tool call
/// and a reply each, so four blocks a turn.
const int turns = 1000;

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  testWidgets("a long chat scrolls", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);

    final store = ClientStore(dispatch: (_) {});
    final blocks = longChat();
    store
      ..apply(
        const SessionUpdate(session: ReadySessionView(account: readyAccount)),
      )
      ..apply(
        const ChatUpdate(
          chat: ChatView(
            id: "long",
            home: "cloud",
            title: "A long chat",
            run: RunView.idle,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
        ),
      )
      ..apply(
        BlocksUpdate(
          chat: "long",
          keys: [for (final block in blocks) block.key],
          blocks: blocks,
        ),
      );
    await tester.pumpWidget(LexeBotApp(store: store));
    await tester.pumpAndSettle();

    final list = find
        .descendant(
          of: find.byType(BlockListView),
          matching: find.byType(Scrollable),
        )
        .first;

    // Fling up through the chat and back down.
    await binding.watchPerformance(() async {
      for (var i = 0; i < 6; i++) {
        await tester.fling(list, const Offset(0, 1600), 4000);
        await tester.pumpAndSettle();
      }
      for (var i = 0; i < 6; i++) {
        await tester.fling(list, const Offset(0, -1600), 4000);
        await tester.pumpAndSettle();
      }
    }, reportKey: "scroll");
  }, timeout: const Timeout(Duration(minutes: 10)));

  testWidgets("a long reply streams in", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);

    final store = ClientStore.client(
      AppClient.fake(scenario: "signed_in", pays: rs.Pays.here),
    );
    addTearDown(store.close);
    await tester.pumpWidget(LexeBotApp(store: store));

    // Pumps a frame at a time, as the client's updates land, until `done`.
    Future<void> until(bool Function() done) async {
      final end = DateTime.now().add(const Duration(minutes: 2));
      while (!done()) {
        if (DateTime.now().isAfter(end)) fail("Timed out");
        await tester.pump(const Duration(milliseconds: 16));
      }
    }

    AssistantBlockContent? reply() => [
      for (final key in store.blocks.keys)
        if (store.blocks[key].value.content
            case final AssistantBlockContent reply)
          reply,
    ].lastOrNull;

    await until(() => store.session.value is ReadySessionView);
    // The fake streams a long reply to a message with "long" in it, from
    // the cloud home once it has woken.
    store.dispatch(const rs.SendIntent(text: "Write me a long report"));
    await until(() => reply() != null);
    await binding.watchPerformance(() async {
      await until(() => !reply()!.streaming);
      // A streaming reply's dot never stops, so the frames settle only now
      // that the reply is done.
      await tester.pumpAndSettle();
    }, reportKey: "stream");
  }, timeout: const Timeout(Duration(minutes: 10)));
}

/// A chat of [turns] turns.
List<Block> longChat() {
  final random = Random(1);
  return [
    for (var turn = 0; turn < turns; turn++) ...[
      Block(
        key: "u$turn",
        at: turn,
        content: UserBlockContent(
          node: "u$turn",
          text: "Question $turn: ${words(random, 8 + random.nextInt(30))}",
          inlines: const [],
          attachments: const [],
          mine: true,
          continues: false,
        ),
      ),
      Block(
        key: "r$turn",
        at: turn,
        content: ReasoningBlockContent(
          node: "r$turn",
          markdown: [ParagraphMdBlock(inlines: inlines(random, 40))],
          streaming: false,
        ),
      ),
      Block(
        key: "t$turn",
        at: turn,
        content: ToolCallBlockContent(
          node: "t$turn",
          name: "shell",
          title: ToolTitle(action: "Ran", detail: "ls -la ~/notes/$turn"),
          input: '{"command": "ls -la ~/notes/$turn"}',
          status: ToolStatus.done,
          output: [TextOutputPart(text: "total ${random.nextInt(99)}\n")],
          watch: false,
          effects: const [],
        ),
      ),
      Block(
        key: "a$turn",
        at: turn,
        content: AssistantBlockContent(
          node: "a$turn",
          markdown: reply(random, paragraphs: 1 + random.nextInt(4)),
          streaming: false,
          model: "deepseek-v4.1-flash",
        ),
      ),
    ],
  ];
}

const List<String> _words = [
  "the",
  "agent",
  "notes",
  "file",
  "computer",
  "lisbon",
  "report",
  "summary",
  "**bold**",
  "*quiet*",
  "`code`",
  "sealed",
  "keys",
  "only",
  "you",
  "see",
  "data",
  "with",
  "a",
  "of",
  "and",
  "to",
  "from",
  "it",
  "runs",
  "while",
];

String words(Random random, int count) => [
  for (var i = 0; i < count; i++) _words[random.nextInt(_words.length)],
].join(" ");

/// `count` words as a paragraph's inlines, as the core parses them: runs of
/// plain text, and the bold, italic and code words apart.
List<Inline> inlines(Random random, int count) {
  final inlines = <Inline>[];
  var text = "";
  void word(Inline? styled, String plain) {
    if (styled == null) {
      text += plain;
      return;
    }
    if (text.isNotEmpty) inlines.add(TextInline(text: text));
    inlines.add(styled);
    text = "";
  }

  for (var i = 0; i < count; i++) {
    if (i > 0) word(null, " ");
    final w = _words[random.nextInt(_words.length)];
    word(switch (w) {
      "**bold**" => const StrongInline(inlines: [TextInline(text: "bold")]),
      "*quiet*" => const EmphasisInline(inlines: [TextInline(text: "quiet")]),
      "`code`" => const CodeInline(text: "code"),
      _ => null,
    }, w);
  }
  if (text.isNotEmpty) inlines.add(TextInline(text: text));
  return inlines;
}

/// A reply of `paragraphs` paragraphs, with a list, a code block or a table
/// now and then.
List<MdBlock> reply(Random random, {required int paragraphs}) => [
  for (var i = 0; i < paragraphs; i++) ...[
    ParagraphMdBlock(inlines: inlines(random, 20 + random.nextInt(50))),
    ...switch (random.nextInt(6)) {
      0 => [
        ListMdBlock(
          items: [
            for (var j = 0; j < 3; j++)
              ListItem(blocks: [ParagraphMdBlock(inlines: inlines(random, 6))]),
          ],
        ),
      ],
      1 => [
        const CodeMdBlock(
          lang: "sh",
          text: "ls -la ~/notes\ncat todo.md | head -n 5\n",
        ),
      ],
      2 => [
        const TableMdBlock(
          align: [rs.Align.none, rs.Align.right],
          head: [
            [TextInline(text: "File")],
            [TextInline(text: "Size")],
          ],
          rows: [
            [
              [TextInline(text: "a.md")],
              [TextInline(text: "1 KB")],
            ],
            [
              [TextInline(text: "b.md")],
              [TextInline(text: "2 KB")],
            ],
          ],
        ),
      ],
      _ => const <MdBlock>[],
    },
  ],
];
