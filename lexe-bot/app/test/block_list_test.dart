import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        AttachmentView,
        Block,
        BlocksUpdate,
        ChatUpdate,
        ChatView,
        CodeMdBlock,
        CreditsUpdate,
        PendingSendBlockContent,
        RunView,
        ShowBranchIntent,
        TextOutputPart,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        UserBlockContent;
import 'package:flutter/gestures.dart' show PointerScrollEvent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme, Space;
import 'package:lexe_bot/widget/block_list.dart'
    show BlockListView, BlockListViewState;
import 'package:lexe_bot/widget/blocks.dart'
    show AssistantMessage, BlockActions, EditMessage, FileChip, ToolCallCard;
import 'package:lexe_bot/widget/components.dart' show SidewaysScroll;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/credit_status.dart' show CreditStatus;
import 'package:lexe_bot/widget/markdown.dart' show CodeBlock;

import 'credit_views.dart' show creditsView;
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart';

/// A reply of `lines` lines.
Block reply(String key, int lines, {bool streaming = true}) => replyBlock(
  key,
  List.filled(lines, "A line of a reply that streams.").join("\n\n"),
  streaming: streaming,
);

/// A chat of 30 messages and a reply, or of `blocks`, with animations off if
/// `still`, and its turn in `run`, in `store` if one is given.
Future<TestStore> pumpList(
  WidgetTester tester, {
  List<Block>? blocks,
  bool still = false,
  RunView run = RunView.idle,
  TestStore? store,
  ThemeData? theme,
}) async {
  final t = (store ?? TestStore())..signIn();
  t.openChat(
    blocks ??
        [
          for (var i = 0; i < 30; i++) userBlock("u$i", "Message $i"),
          reply("last", 1),
        ],
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: theme ?? LxTheme.light(),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: still),
        child: child!,
      ),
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
            run: run,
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
  return t;
}

/// Chat `a` of 60 messages and a reply, or of `blocks`, in its page, with
/// `run` running.
Future<TestStore> pumpChat(
  WidgetTester tester,
  RunView run, {
  List<Block>? blocks,
}) async {
  final t = TestStore()..signIn();
  t.openChat(
    blocks ??
        [
          for (var i = 0; i < 60; i++) userBlock("u$i", "Message $i"),
          reply("last", 4),
        ],
  );
  t.apply(
    ChatUpdate(
      chat: ChatView(
        id: "a",
        home: "cloud",
        title: "Look at my notes",
        run: run,
        modelQuiet: false,
        pending: false,
        held: true,
        browser: false,
      ),
    ),
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  return t;
}

Future<void> scrollUp(WidgetTester tester, double pixels) async {
  await tester.drag(find.byType(BlockListView), Offset(0, pixels));
  await tester.pump(const Duration(seconds: 1));
}

/// Pumps a frame that lays out a change, and one for any scroll it starts.
Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

/// The size of the button to the bottom, 0 while it doesn't show.
double buttonScale(WidgetTester tester) => tester
    .widget<AnimatedScale>(
      find.ancestor(
        of: find.byTooltip("Scroll to the bottom"),
        matching: find.byType(AnimatedScale),
      ),
    )
    .scale;

ScrollPosition position(WidgetTester tester) => tester
    .state<ScrollableState>(
      find
          .descendant(
            of: find.byType(BlockListView),
            matching: find.byType(Scrollable),
          )
          .first,
    )
    .position;

void grow(TestStore t, int lines) =>
    t.apply(BlocksUpdate(chat: "a", blocks: [reply("last", lines)]));

AttachmentView file(String name) =>
    AttachmentView(hash: "hash-$name", name: name, mediaType: "", size: 2048);

/// 500 blocks of mixed heights, `b0` the oldest: the user's of a line, and
/// replies of 1 to 16 lines.
List<Block> fiveHundred() => [
  for (var i = 0; i < 500; i++)
    i.isEven
        ? userBlock("b$i", "Message $i")
        : reply("b$i", 1 + (i * 7) % 16, streaming: false),
];

/// Chat `b` opening; its blocks come after.
const openB = ChatUpdate(
  chat: ChatView(
    id: "b",
    home: "cloud",
    title: "Five hundred",
    run: RunView.idle,
    modelQuiet: false,
    pending: false,
    held: true,
    browser: false,
  ),
);

/// Chat `b`'s blocks, [fiveHundred].
BlocksUpdate blocksOfB() {
  final blocks = fiveHundred();
  return BlocksUpdate(
    chat: "b",
    keys: [for (final block in blocks) block.key],
    blocks: blocks,
  );
}

/// Where block `key`'s top is on screen, and the list's top.
(double, double) tops(WidgetTester tester, String key) => (
  tester.getTopLeft(find.byKey(ValueKey(key))).dy,
  tester.getTopLeft(find.byType(BlockListView)).dy,
);

/// The strength of block `key`'s mark, from 0 to 1.
double markOf(WidgetTester tester, String key) {
  final box = tester.widget<ColoredBox>(
    find
        .descendant(
          of: find.byKey(ValueKey(key)),
          matching: find.byType(ColoredBox),
        )
        .first,
  );
  return box.color.a / 0.18;
}

/// The list's opacity: 0 while it hides a jump.
double opacityOf(WidgetTester tester) => tester
    .widget<Opacity>(
      find
          .descendant(
            of: find.byType(BlockListView),
            matching: find.byType(Opacity),
          )
          .first,
    )
    .opacity;

/// Whether block `key` shows with its top at the top of the list.
bool atTop(WidgetTester tester, String key) {
  if (find.byKey(ValueKey(key)).evaluate().isEmpty) return false;
  final (top, listTop) = tops(tester, key);
  return (top - (listTop + Space.s400)).abs() < 1.0;
}

/// Pumps frame by frame until the list shows block `key` at its top, and
/// returns how many frames it painted nothing first. Before then, a frame may
/// show the list only as it was, with block `was` where it was.
Future<int> landAt(WidgetTester tester, String key, {String? was}) async {
  final wasTop = was == null ? null : tops(tester, was).$1;
  // The frame that takes the jump, one a move, one that finds the block
  // there, and one that shows it.
  final most = 1 + BlockListViewState.maxJumpMoves + 2;
  var hidden = 0;
  for (var frame = 1; frame <= most; frame++) {
    await tester.pump();
    if (opacityOf(tester) == 0.0) {
      hidden++;
    } else if (atTop(tester, key)) {
      return hidden;
    } else {
      expect(wasTop, isNotNull, reason: "frame $frame showed the list moved");
      expect(tops(tester, was!).$1, wasTop, reason: "frame $frame moved");
    }
  }
  fail("$key isn't at the top after $most frames");
}

void main() {
  testWidgets("shows the files a message carries, and a pending send's", (
    tester,
  ) async {
    await pumpList(
      tester,
      blocks: [
        Block(
          key: "1",
          at: 1,
          content: UserBlockContent(
            node: "node-1",
            text: "",
            shown: const [],
            attachments: [file("notes.txt"), file("plan.md")],
            mine: true,
            continues: false,
          ),
        ),
        Block(
          key: "2",
          content: PendingSendBlockContent(
            text: "And this",
            shown: const [],
            attachments: [file("photo.png")],
            continues: false,
          ),
        ),
      ],
    );

    for (final name in ["notes.txt", "plan.md", "photo.png"]) {
      expect(find.widgetWithText(FileChip, name), findsOne);
    }
    expect(find.text("2.0 KB"), findsExactly(3));
    expect(find.text("And this"), findsOne);
  });

  testWidgets("follows the last block as it grows", (tester) async {
    final t = await pumpList(tester);
    for (final lines in [3, 8, 20]) {
      grow(t, lines);
      await tester.pump();
      expect(position(tester).pixels, 0.0);
      // The last block's bottom stays at the list's bottom.
      final bottom = tester.getBottomLeft(find.byType(AssistantMessage)).dy;
      expect(
        bottom,
        closeTo(tester.getBottomLeft(find.byType(Scaffold)).dy, 40),
      );
    }
  });

  testWidgets("redraws only the block an update changes, in a chat of 400", (
    tester,
  ) async {
    final t = await pumpList(
      tester,
      blocks: [
        for (var i = 0; i < 399; i++) userBlock("u$i", "Message $i"),
        reply("last", 1),
      ],
    );
    final redrawn = <String>[];
    debugOnRebuildDirtyWidget = (element, _) {
      if (element.widget case ValueListenableBuilder<Block>(
        :final valueListenable,
      )) {
        redrawn.add(valueListenable.value.key);
      }
    };
    try {
      for (final lines in [2, 3, 4]) {
        grow(t, lines);
        await tester.pump();
      }
    } finally {
      debugOnRebuildDirtyWidget = null;
    }
    expect(redrawn, ["last", "last", "last"]);
  });

  testWidgets("holds still while scrolled up", (tester) async {
    final t = await pumpList(tester);
    grow(t, 4);
    await tester.pump();
    await tester.drag(find.byType(BlockListView), const Offset(0, 300));
    await tester.pump(const Duration(seconds: 1));
    final message = find.text("Message 25");
    final before = tester.getTopLeft(message).dy;

    // The last block grows below the reader, then a new one arrives.
    grow(t, 12);
    await tester.pump();
    expect(tester.getTopLeft(message).dy, closeTo(before, 0.5));
    t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [...t.store.blocks.keys, "next"],
        blocks: [userBlock("next", "Another")],
      ),
    );
    await tester.pump();
    expect(tester.getTopLeft(message).dy, closeTo(before, 0.5));
  });

  testWidgets("hides the button to the bottom as the long reply below the "
      "reader goes", (tester) async {
    final before = [
      userBlock("u0", "Message 0"),
      reply("r0", 1, streaming: false),
    ];
    final t = await pumpList(
      tester,
      blocks: [
        ...before,
        userBlock("u1", "Message 1"),
        reply("last", 30, streaming: false),
      ],
    );
    await settle(tester);
    position(tester).jumpTo(position(tester).maxScrollExtent);
    await settle(tester);
    expect(buttonScale(tester), 1.0);

    // This leaves the list past its end, so its layout starts a scroll.
    t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [for (final block in before) block.key],
        blocks: const [],
      ),
    );
    await settle(tester);
    expect(position(tester).pixels, 0.0);
    expect(buttonScale(tester), 0.0);
  });

  for (final (sent, run) in [
    ("A message", RunView.idle),
    ("A steer while a turn runs", RunView.thinking),
  ]) {
    testWidgets("$sent sent from far up takes the list to its end", (
      tester,
    ) async {
      final t = await pumpChat(tester, run);
      await scrollUp(tester, 1500);
      expect(position(tester).pixels, greaterThan(1000.0));

      await tester.enterText(find.byType(TextField), "Over here");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
      // The client shows the message as it takes it.
      t.apply(
        BlocksUpdate(
          chat: "a",
          keys: [...t.store.blocks.keys, "sent"],
          blocks: [
            const Block(
              key: "sent",
              content: PendingSendBlockContent(
                text: "Over here",
                shown: [],
                attachments: [],
                continues: false,
              ),
            ),
          ],
        ),
      );
      await tester.pump();
      expect(position(tester).pixels, 0.0);
      expect(find.text("Over here"), findsOne);
    });
  }

  testWidgets("follows a message whose row comes in the frame that takes the "
      "list to its end", (tester) async {
    final t = await pumpChat(tester, RunView.idle);
    await scrollUp(tester, 300);
    expect(position(tester).pixels, greaterThan(200.0));

    await tester.enterText(find.byType(TextField), "Over here");
    await tester.pump();
    await tester.tap(find.byTooltip("Send"));
    void show(List<Block> blocks) => t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [...t.store.blocks.keys, for (final block in blocks) block.key],
        blocks: blocks,
      ),
    );
    show([userBlock("sent", "Over here")]);
    await settle(tester);
    expect(position(tester).pixels, 0.0);

    // So does the reply, which would else stream below the screen.
    show([reply("answer", 4)]);
    await settle(tester);
    expect(position(tester).pixels, 0.0);
  });

  testWidgets("holds still in its page as the user types and a reply "
      "streams in", (tester) async {
    final t = await pumpChat(tester, RunView.thinking);
    t.apply(
      CreditsUpdate(credits: creditsView(null, summary: creditSummary())),
    );
    await settle(tester);
    await scrollUp(tester, 600);
    final message = find.text("Message 50", skipOffstage: false);
    final before = tester.getTopLeft(message).dy;

    await tester.enterText(find.byType(TextField), "Over");
    await settle(tester);
    expect(tester.getTopLeft(message).dy, closeTo(before, 0.5));

    // The reply grows, then the next block arrives.
    grow(t, 12);
    await settle(tester);
    expect(tester.getTopLeft(message).dy, closeTo(before, 0.5));
    t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [...t.store.blocks.keys, "next"],
        blocks: [reply("next", 2)],
      ),
    );
    await settle(tester);
    expect(tester.getTopLeft(message).dy, closeTo(before, 0.5));
  });

  testWidgets("keeps a card the user opened open as it scrolls away and "
      "back", (tester) async {
    const listing = "ideas.md\ntodo.md";
    final t = await pumpList(
      tester,
      blocks: [
        userBlock("u0", "What's in my notes?"),
        const Block(
          key: "call",
          content: ToolCallBlockContent(
            node: "n-call",
            name: "shell",
            title: ToolTitle(action: "Ran", detail: "ls ~/notes"),
            input: '{"command": "ls ~/notes"}',
            status: ToolStatus.done,
            output: [TextOutputPart(text: listing)],
            effects: [],
            watch: false,
          ),
        ),
      ],
    );
    // The finished turn's call is in its steps, which open first.
    await tester.tap(find.text("1 step"));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ToolCallCard));
    await tester.pumpAndSettle();
    expect(find.text(listing), findsOne);

    // The next turns take its card out of the list's built rows.
    final next = [for (var i = 1; i < 30; i++) userBlock("u$i", "Message $i")];
    t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [...t.store.blocks.keys, for (final block in next) block.key],
        blocks: next,
      ),
    );
    await settle(tester);
    expect(find.byType(ToolCallCard, skipOffstage: false), findsNothing);

    await tester.dragUntilVisible(
      find.byType(ToolCallCard),
      find.byType(BlockListView),
      const Offset(0, 300),
    );
    await tester.pumpAndSettle();
    expect(find.text(listing, skipOffstage: false), findsOne);
  });

  testWidgets("keeps lines the user wrapped wrapped as they scroll away and "
      "back", (tester) async {
    final long = "echo ${"wrap " * 60}";
    final t = await pumpList(
      tester,
      blocks: [
        userBlock("u0", "What's in my notes?"),
        Block(
          key: "call",
          content: ToolCallBlockContent(
            node: "n-call",
            name: "shell",
            title: const ToolTitle(action: "Ran", detail: "ls ~/notes"),
            input: '{"command": "ls ~/notes"}',
            status: ToolStatus.done,
            output: [TextOutputPart(text: long)],
            effects: [],
            watch: false,
          ),
        ),
        Block(
          key: "reply",
          at: 2,
          content: AssistantBlockContent(
            node: "n-reply",
            markdown: [
              CodeMdBlock(lang: "sh", text: "ls"),
              CodeMdBlock(lang: "sh", text: long),
            ],
            streaming: false,
            model: "deepseek-v4.1-flash",
          ),
        ),
      ],
    );
    final wrap = find.widgetWithIcon(IconButton, LxIcons.wrap);
    final wrapCode = find.descendant(
      of: find.byType(CodeBlock),
      matching: wrap,
    );
    final wrapOutput = find.descendant(
      of: find.byType(ToolCallCard),
      matching: wrap,
    );

    /// Whether the `i`th text `text` scrolls sideways, rather than wrapping.
    bool scrolls(String text, [int i = 0]) => find
        .ancestor(
          of: find.text(text, findRichText: true, skipOffstage: false).at(i),
          matching: find.byType(SidewaysScroll),
        )
        .evaluate()
        .isNotEmpty;

    // The finished turn's call is in its steps, which open first.
    await tester.tap(find.text("1 step"));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ToolCallCard));
    await tester.pumpAndSettle();
    await tester.tap(wrapOutput);
    await tester.tap(wrapCode);
    await tester.pumpAndSettle();
    expect([scrolls(long), scrolls(long, 1)], [false, false]);

    // The next turns take them out of the list's built rows.
    final next = [for (var i = 1; i < 30; i++) userBlock("u$i", "Message $i")];
    t.apply(
      BlocksUpdate(
        chat: "a",
        keys: [...t.store.blocks.keys, for (final block in next) block.key],
        blocks: next,
      ),
    );
    await settle(tester);
    expect(find.byType(CodeBlock, skipOffstage: false), findsNothing);
    expect(find.byType(ToolCallCard, skipOffstage: false), findsNothing);

    await tester.dragUntilVisible(
      find.byType(ToolCallCard),
      find.byType(BlockListView),
      const Offset(0, 300),
    );
    await tester.pumpAndSettle();
    // The output and the long code block, but not the short one.
    expect(
      [scrolls(long), scrolls(long, 1), scrolls("ls")],
      [false, false, true],
    );
    expect(tester.widget<IconButton>(wrapOutput).isSelected, isTrue);
  });

  group("a search hit's message", () {
    for (final (where, key) in [
      ("near the start", "b3"),
      ("in the middle", "b251"),
      ("near the end", "b490"),
    ]) {
      testWidgets("goes to a block $where of 500, its top at the top, "
          "showing none of the way", (tester) async {
        final t = await pumpList(tester, blocks: fiveHundred());
        t.store.openChat("a", at: key);
        await landAt(tester, key, was: "b499");
        expect(t.store.jump.value, isNull);
        // There it holds still, marked, fading within 2 s.
        final pixels = position(tester).pixels;
        await tester.pump();
        expect(position(tester).pixels, pixels);
        expect(markOf(tester, key), 1.0);
        await tester.pump(const Duration(seconds: 1));
        expect(markOf(tester, key), inExclusiveRange(0.0, 1.0));
        await tester.pump(const Duration(seconds: 1));
        expect(markOf(tester, key), 0.0);
      });
    }

    testWidgets("goes to a block in view in one move, hiding nothing", (
      tester,
    ) async {
      final t = await pumpList(tester);
      // The highest message in view, its top above the list's.
      final key = [
        for (var i = 0; i < 30; i++) "u$i",
      ].firstWhere((key) => find.byKey(ValueKey(key)).evaluate().isNotEmpty);
      t.store.openChat("a", at: key);
      expect(await landAt(tester, key, was: "last"), 0);
      await tester.pump();
      expect(markOf(tester, key), 1.0);
    });

    testWidgets("goes to a short message between long replies", (tester) async {
      final t = await pumpList(
        tester,
        blocks: [
          for (var i = 0; i < 14; i++)
            i.isEven
                ? userBlock("b$i", "Message $i")
                : reply(
                    "b$i",
                    {1, 5, 9}.contains(i) ? 200 : 2,
                    streaming: false,
                  ),
        ],
      );
      var was = "b13";
      for (final key in ["b2", "b6"]) {
        t.store.openChat("a", at: key);
        await landAt(tester, key, was: was);
        await settle(tester);
        was = key;
      }
    });

    testWidgets("takes no input while it hides the list", (tester) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.openChat("a", at: "b3");
      // The frame that takes the jump, then the first it hides.
      await tester.pump();
      await tester.pump();
      expect(opacityOf(tester), 0.0);

      // A drag, a tap and a wheel's turn on the list reach nothing.
      final pixels = position(tester).pixels;
      final list = find.byType(ListView);
      await tester.drag(list, const Offset(0, 300), warnIfMissed: false);
      await tester.tap(list, warnIfMissed: false);
      await tester.sendEventToBinding(
        PointerScrollEvent(
          position: tester.getCenter(list),
          scrollDelta: const Offset(0, -400),
        ),
      );
      expect(position(tester).pixels, pixels);
      await landAt(tester, "b3");
    });

    testWidgets("marks the block without a fade with animations off", (
      tester,
    ) async {
      final t = await pumpList(tester, blocks: fiveHundred(), still: true);
      t.store.openChat("a", at: "b251");
      await landAt(tester, "b251", was: "b499");
      await tester.pump(const Duration(milliseconds: 1900));
      expect(markOf(tester, "b251"), 1.0);
      await tester.pump(const Duration(milliseconds: 200));
      expect(markOf(tester, "b251"), 0.0);
    });

    testWidgets("stays at the end for a block the chat hasn't", (tester) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.openChat("a", at: "gone");
      await settle(tester);
      expect(position(tester).pixels, 0.0);
      expect(t.store.jump.value, isNull);
    });

    testWidgets("holds still after the jump as blocks come, and goes back "
        "to the latest", (tester) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.openChat("a", at: "b251");
      await landAt(tester, "b251", was: "b499");
      await settle(tester);
      final (before, _) = tops(tester, "b251");

      // A reply streams in, then grows: no jump back, nor to the end.
      t.apply(
        BlocksUpdate(
          chat: "a",
          keys: [...t.store.blocks.keys, "last"],
          blocks: [reply("last", 2)],
        ),
      );
      await settle(tester);
      grow(t, 20);
      await settle(tester);
      expect(tops(tester, "b251").$1, closeTo(before, 0.5));

      // Frame by frame, as the blocks below lay out on the way down.
      await tester.tap(find.byTooltip("Scroll to the bottom"));
      for (var i = 0; i < 30; i++) {
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect(position(tester).pixels, 0.0);
    });

    testWidgets("opens another chat at the block, painting none of its end", (
      tester,
    ) async {
      final t = await pumpChat(tester, RunView.idle);
      t.store.openChat("b", at: "b251");
      // The open chat stays as it was until the other opens.
      await settle(tester);
      expect(position(tester).pixels, 0.0);
      expect(t.store.jump.value, (chat: "b", key: "b251", mark: true));

      t.apply(openB);
      // Its blocks come a frame later, and the jump waits for them.
      await tester.pump();
      await tester.pump();
      expect(opacityOf(tester), 0.0);
      expect(t.store.jump.value, isNotNull);
      t.apply(blocksOfB());
      // Every frame until the block shows paints nothing.
      await landAt(tester, "b251");
    });

    testWidgets("shows a chat at its end once the jump that waits for its "
        "blocks is dropped", (tester) async {
      final t = await pumpChat(tester, RunView.idle);
      t.store.openChat("b", at: "b251");
      t.apply(openB);
      await tester.pump();
      await tester.pump();
      expect(opacityOf(tester), 0.0);

      // The chat opened again, as by its title's hit, drops the jump.
      t.store.openChat("b");
      t.apply(blocksOfB());
      await settle(tester);
      expect(opacityOf(tester), 1.0);
      expect(position(tester).pixels, 0.0);
      await scrollUp(tester, 300);
      expect(position(tester).pixels, greaterThan(0.0));
    });

    testWidgets("lands, showing none of the way, though a later jump is "
        "dropped meanwhile", (tester) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.openChat("a", at: "b3");
      // The frame that takes the jump and makes its first move.
      await tester.pump();

      // Another hit in the chat, then its title's, while the first looks.
      t.store
        ..openChat("a", at: "b251")
        ..openChat("a");
      await landAt(tester, "b3");
      // The first frame to show the list shows the jump's end.
      expect(markOf(tester, "b3"), 1.0);
    });
  });

  group("a switch of versions", () {
    /// Switches to the version `version` shows, after the first `kept` blocks
    /// of [fiveHundred].
    void show(TestStore t, int kept, List<Block> version) {
      final node = "node-${version.first.key}";
      t.store.dispatch(ShowBranchIntent(chat: "a", node: node));
      final keys = [
        ...t.store.blocks.keys.take(kept),
        ...version.map((b) => b.key),
      ];
      t.apply(BlocksUpdate(chat: "a", keys: keys, blocks: version));
    }

    /// Pumps frame by frame until the list shows block `key` at its top,
    /// unmarked.
    Future<void> reach(WidgetTester tester, String key) async {
      // The frame that shows the switch, one a move, one that finds the
      // block there, and one that shows it.
      for (
        var frame = 0;
        frame < BlockListViewState.maxJumpMoves + 3;
        frame++
      ) {
        await tester.pump();
        if (opacityOf(tester) == 1.0 && atTop(tester, key)) {
          expect(markOf(tester, key), 0.0);
          return;
        }
      }
      fail("$key isn't at the top");
    }

    testWidgets("shows an answer's message at the top, unmarked", (
      tester,
    ) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      show(t, 499, [reply("v2", 40, streaming: false)]);
      await reach(tester, "b498");
      expect(t.store.jump.value, isNull);
    });

    testWidgets("shows a message's edit at the top", (tester) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.openChat("a", at: "b250");
      await landAt(tester, "b250", was: "b499");
      await settle(tester);

      show(t, 250, [
        userBlock("v2", "Message 250, edited"),
        reply("v2r", 40, streaming: false),
      ]);
      await reach(tester, "v2");
    });

    testWidgets("forgets a switch the client drops as the turn opens", (
      tester,
    ) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.dispatch(const ShowBranchIntent(chat: "a", node: "node-v2"));
      // The turn opened before the switch reached the client, which sent
      // nothing.
      t.apply(
        const ChatUpdate(
          chat: ChatView(
            id: "a",
            home: "cloud",
            title: "Look at my notes",
            run: RunView.thinking,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
        ),
      );
      t.apply(const ChatUpdate(chat: chatView));

      // The version shows later, as by another device's switch: the list
      // stays at its end.
      final version = [reply("v2", 40, streaming: false)];
      final keys = [
        ...t.store.blocks.keys.take(499),
        ...version.map((b) => b.key),
      ];
      t.apply(BlocksUpdate(chat: "a", keys: keys, blocks: version));
      await settle(tester);
      expect(t.store.jump.value, isNull);
      expect(position(tester).pixels, 0.0);
    });

    testWidgets("waits for the version, as blocks come before it", (
      tester,
    ) async {
      final t = await pumpList(tester, blocks: fiveHundred());
      t.store.dispatch(const ShowBranchIntent(chat: "a", node: "node-v2"));
      t.apply(BlocksUpdate(chat: "a", blocks: [reply("b499", 2)]));
      await settle(tester);
      expect(t.store.jump.value, isNull);
      expect(position(tester).pixels, 0.0);

      show(t, 499, [reply("v2", 40, streaming: false)]);
      await reach(tester, "b498");
    });
  });

  group("a person's long message", () {
    String lines(int n) => [for (var i = 1; i <= n; i++) "line $i"].join("\n");
    Iterable<String> texts(WidgetTester tester, String start) => tester
        .widgetList<Text>(find.byType(Text))
        .map((text) => text.data ?? "")
        .where((data) => data.startsWith(start));

    testWidgets("shows whole while short", (tester) async {
      await pumpList(tester, blocks: [userBlock("1", lines(40))]);
      expect(find.text(lines(40)), findsOne);
      expect(find.textContaining("Show all"), findsNothing);
    });

    testWidgets("shows cut while long, all of it once open, and copies all "
        "of it", (tester) async {
      final text = lines(1000);
      await pumpList(tester, blocks: [userBlock("1", text)]);
      expect(texts(tester, "line "), [lines(40)]);

      await tester.tap(find.text("Show all (1,000 lines)"));
      await tester.pump();
      // In pieces, each a run of whole lines.
      expect(texts(tester, "line ").length, greaterThan(1));
      expect(texts(tester, "line ").join("\n"), text);
      await tester.tap(find.text("Show less"));
      await tester.pump();
      expect(texts(tester, "line "), [lines(40)]);

      final copied = copies(tester);
      await tester.longPress(find.text(lines(40)));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Copy message"));
      await tester.pumpAndSettle();
      expect(copied, [text]);
    });

    testWidgets("lays a long line out in pieces once open", (tester) async {
      final text = "a" * 1000000;
      await pumpList(tester, blocks: [userBlock("1", text)]);
      expect(find.text("a" * 4000), findsOne);

      await tester.tap(find.text("Show all (1 line)"));
      await tester.pump();
      final pieces = texts(tester, "a").toList();
      expect(pieces, hasLength(245));
      expect(pieces.every((piece) => piece.length <= 4096), isTrue);
      expect(pieces.join(), text);
    });

    testWidgets("shows cut as it sends", (tester) async {
      await pumpList(
        tester,
        blocks: [
          Block(
            key: "1",
            content: PendingSendBlockContent(
              text: lines(100),
              shown: const [],
              attachments: const [],
              continues: false,
            ),
          ),
        ],
      );
      expect(texts(tester, "line "), [lines(40)]);
      expect(find.text("Show all (100 lines)"), findsOne);
    });
  });

  group("a phone's keyboard", () {
    /// The bottom safe area while the keyboard is closed.
    const safeArea = 34.0;

    /// The keyboard's heights on its way up, and down.
    const opening = [20.0, 90.0, 180.0, 260.0, 300.0];
    const closing = [260.0, 180.0, 90.0, 20.0, 0.0];

    /// Brings the keyboard to `height`, which covers the safe area.
    void setKeyboard(WidgetTester tester, double height) {
      final view = tester.view;
      final ratio = view.devicePixelRatio;
      view.padding = FakeViewPadding(
        bottom: (safeArea - height).clamp(0.0, safeArea) * ratio,
      );
      view.viewInsets = FakeViewPadding(bottom: height * ratio);
    }

    /// Slides the keyboard through `heights`, a frame each, and returns what
    /// `read` gives after each frame.
    Future<List<double>> slide(
      WidgetTester tester,
      List<double> heights,
      double Function() read,
    ) async {
      final values = <double>[];
      for (final height in heights) {
        setKeyboard(tester, height);
        await tester.pump();
        values.add(read());
      }
      // A frame for what follows the slide, such as the button.
      await settle(tester);
      return values..add(read());
    }

    /// A phone, its keyboard closed, showing [pumpChat]'s chat.
    Future<TestStore> pumpPhone(
      WidgetTester tester, {
      Size size = const Size(390, 844),
      RunView run = RunView.idle,
      List<Block>? blocks,
    }) async {
      final view = tester.view;
      addTearDown(view.reset);
      view.physicalSize = size * view.devicePixelRatio;
      view.viewPadding = FakeViewPadding(
        bottom: safeArea * view.devicePixelRatio,
      );
      setKeyboard(tester, 0);
      return pumpChat(tester, run, blocks: blocks);
    }

    double topOf(WidgetTester tester, String text) =>
        tester.getTopLeft(find.text(text)).dy;
    Rect list(WidgetTester tester) =>
        tester.getRect(find.byType(BlockListView));
    double inputBottom(WidgetTester tester) =>
        tester.getRect(find.byType(Composer)).bottom;
    Matcher all(double value) => everyElement(closeTo(value, 0.5));

    /// How far the input box rises as the keyboard opens.
    const risen = 300.0 - safeArea;

    final button = find.byTooltip("Scroll to the bottom");
    final newest = find.byType(AssistantMessage);

    /// Brings the list to `offset` from its bottom.
    Future<void> scrollTo(WidgetTester tester, double offset) async {
      position(tester).jumpTo(offset);
      await settle(tester);
      expect(position(tester).pixels, offset);
    }

    testWidgets(
      "resizes the pane without rebuilding its chat rows",
      (tester) async {
        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await pumpPhone(
          tester,
          size: const Size(320, 640),
          blocks: [userBlock("u1", "Hi"), replyBlock("r1", "Hello")],
        );
        await settle(tester);
        final chatList = find.byType(BlockListView);
        final actions = tester.widget<BlockListView>(chatList).actions;
        final controls = find.ancestor(
          of: find.byType(CreditStatus),
          matching: find.byType(SingleChildScrollView),
        );
        final redrawn = <String>[];
        debugOnRebuildDirtyWidget = (element, _) {
          if (element.widget case ValueListenableBuilder<Block>(
            :final valueListenable,
          )) {
            redrawn.add(valueListenable.value.key);
          }
        };
        double height() {
          expect(tester.widget<BlockListView>(chatList).actions, same(actions));
          final pane = tester.getSize(find.byType(ChatPane)).height;
          expect(
            tester.getSize(controls).height,
            lessThanOrEqualTo(pane * 0.75),
          );
          final listHeight = tester.getSize(chatList).height;
          expect(listHeight, greaterThan(0));
          return listHeight;
        }

        try {
          final closed = height();
          expect((await slide(tester, opening, height)).last, lessThan(closed));
          expect((await slide(tester, closing, height)).last, closed);
          expect(redrawn, isEmpty);
          expect(tester.takeException(), isNull);
        } finally {
          debugOnRebuildDirtyWidget = null;
        }
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets("moves the chat with the input box at the bottom", (
      tester,
    ) async {
      await pumpPhone(tester);
      final input = inputBottom(tester);
      double offset() => position(tester).pixels;
      double read() {
        expect(offset(), 0.0);
        expect(buttonScale(tester), 0.0);
        return inputBottom(tester) - tester.getRect(newest).bottom;
      }

      final gap = read();
      expect(await slide(tester, opening, read), all(gap));
      expect(inputBottom(tester), closeTo(input - risen, 0.5));
      expect(await slide(tester, closing, read), all(gap));
      expect(inputBottom(tester), closeTo(input, 0.5));
    });

    for (final (up, message) in [(400.0, "Message 54"), (8.0, "Message 59")]) {
      testWidgets("moves the input box and not the chat scrolled up "
          "${up.round()}", (tester) async {
        await pumpPhone(tester);
        await scrollTo(tester, up);
        final top = topOf(tester, message);
        final input = inputBottom(tester);
        expect(top, inInclusiveRange(list(tester).top, list(tester).center.dy));

        double read() => topOf(tester, message);
        expect(await slide(tester, opening, read), all(top));
        expect(inputBottom(tester), closeTo(input - risen, 0.5));
        expect(position(tester).pixels, closeTo(up + risen, 0.5));

        expect(await slide(tester, closing, read), all(top));
        expect(inputBottom(tester), closeTo(input, 0.5));
        expect(position(tester).pixels, closeTo(up, 0.5));
      });
    }

    testWidgets("brings the chat down once it closes as far as the list was "
        "scrolled up", (tester) async {
      await pumpPhone(tester);
      double read() => topOf(tester, "Message 59");
      await slide(tester, opening, read);
      await scrollTo(tester, 100);
      final top = read();
      final input = inputBottom(tester);

      /// How far the input box came down past the 100.
      double past() =>
          (inputBottom(tester) - input - 100.0).clamp(0.0, double.infinity);
      expect(await slide(tester, closing, () => read() - past()), all(top));
      expect(read() - top, closeTo(risen - 100.0, 0.5));
      expect(position(tester).pixels, 0.0);
    });

    for (final (chat, count) in [("fits above it", 3), ("doesn't", 7)]) {
      testWidgets("moves a short chat with the input box, where the chat "
          "$chat", (tester) async {
        await pumpPhone(
          tester,
          blocks: [
            for (var i = 0; i < count; i++) userBlock("u$i", "Message $i"),
          ],
        );
        final first = find.text("Message 0");
        final top = topOf(tester, "Message 0");
        double read() =>
            inputBottom(tester) - topOf(tester, "Message ${count - 1}");
        final gap = read();
        expect(position(tester).maxScrollExtent, 0.0);
        expect(await slide(tester, opening, read), all(gap));
        expect(position(tester).pixels, 0.0);

        if (count == 3) {
          expect(position(tester).maxScrollExtent, 0.0);
          expect(topOf(tester, "Message 0"), closeTo(top - risen, 0.5));
        } else {
          // The first message left the view, and the list scrolls to it.
          expect(first, findsNothing);
          await scrollTo(tester, position(tester).maxScrollExtent);
          expect(topOf(tester, "Message 0"), greaterThan(list(tester).top));
        }

        await slide(tester, closing, () => topOf(tester, "Message 0"));
        expect(read(), closeTo(gap, 0.5));
        expect(topOf(tester, "Message 0"), closeTo(top, 0.5));
      });
    }

    testWidgets("leaves the offset at the bottom alone, as does all else that "
        "changes the view's height", (tester) async {
      await pumpPhone(tester);
      final height = list(tester).height;
      double offset() => position(tester).pixels;

      // The input box grows, the window shrinks, then the keyboard moves.
      await tester.enterText(find.byType(TextField), "One\nTwo\nThree");
      await settle(tester);
      expect(list(tester).height, lessThan(height));
      expect(offset(), 0.0);
      tester.view.physicalSize =
          const Size(390, 700) * tester.view.devicePixelRatio;
      await settle(tester);
      expect(offset(), 0.0);
      expect(await slide(tester, opening, offset), everyElement(0.0));
      expect(await slide(tester, closing, offset), everyElement(0.0));
    });

    testWidgets("no taller than the safe area, doesn't count for what changes "
        "the view's height next", (tester) async {
      await pumpPhone(tester);
      await scrollTo(tester, 400);
      final height = list(tester).height;
      setKeyboard(tester, 20);
      await tester.pump();
      expect(list(tester).height, height);

      // The input box grows, which leaves the offset as it is.
      await tester.enterText(find.byType(TextField), "One\nTwo\nThree");
      await settle(tester);
      expect(list(tester).height, lessThan(height));
      expect(position(tester).pixels, 400.0);
    });

    testWidgets("covers the newest messages of a chat scrolled up, which a "
        "button scrolls to", (tester) async {
      await pumpPhone(tester);
      await scrollTo(tester, 100);
      double scale() => buttonScale(tester);
      expect(scale(), 0.0);
      expect((await slide(tester, opening, scale)).last, 1.0);
      expect(position(tester).pixels, closeTo(100.0 + risen, 0.5));
      expect(newest, findsNothing);

      await tester.tap(button);
      await settle(tester);
      await settle(tester);
      expect(position(tester).pixels, 0.0);
      expect(tester.getRect(newest).bottom, lessThan(list(tester).bottom));
      expect(scale(), 0.0);
      await slide(tester, closing, scale);

      // Closed with the newest messages covered, it leaves no button.
      await scrollTo(tester, 100);
      expect((await slide(tester, opening, scale)).last, 1.0);
      expect((await slide(tester, closing, scale)).last, 0.0);
    });

    testWidgets("open, lets the list follow a reply at the bottom, and hold "
        "still above it", (tester) async {
      final t = await pumpPhone(tester, run: RunView.thinking);
      double read() => topOf(tester, "Message 59");
      await slide(tester, opening, read);

      await scrollTo(tester, 250);
      final top = read();
      for (final lines in [6, 8]) {
        grow(t, lines);
        await tester.pump();
        expect(read(), closeTo(top, 0.5));
      }

      await scrollTo(tester, 0);
      final bottom = tester.getRect(newest).bottom;
      for (final lines in [10, 14, 20]) {
        grow(t, lines);
        await tester.pump();
        expect(position(tester).pixels, 0.0);
        expect(tester.getRect(newest).bottom, closeTo(bottom, 0.5));
      }
    });

    testWidgets("scrolls a message being edited into view", (tester) async {
      await pumpPhone(
        tester,
        blocks: [for (var i = 0; i < 20; i++) userBlock("u$i", "Message $i")],
      );
      await tester.longPress(find.text("Message 19"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Edit message"));
      await tester.pumpAndSettle();
      final field = find.descendant(
        of: find.byType(EditMessage),
        matching: find.byType(EditableText),
      );
      final state = tester.state<EditableTextState>(field);
      expect(state.widget.focusNode.hasFocus, isTrue);
      final closed = tester.getRect(field);
      double bottom() => tester.getRect(field).bottom;
      await slide(tester, opening, bottom);
      expect(closed.bottom, greaterThan(list(tester).bottom));
      expect(bottom(), lessThanOrEqualTo(list(tester).bottom));
    });

    /// A tool call whose output is of `lines` lines.
    Block call(int lines) => Block(
      key: "call",
      content: ToolCallBlockContent(
        node: "n-call",
        name: "shell",
        title: const ToolTitle(action: "Ran", detail: "ls ~/notes"),
        input: '{"command": "ls ~/notes"}',
        status: ToolStatus.done,
        output: [TextOutputPart(text: List.filled(lines, "a.md").join("\n"))],
        effects: const [],
        watch: false,
      ),
    );

    /// [call] with 40 messages above it and `below` under it.
    List<Block> callAbove(int below) => [
      for (var i = 0; i < 40; i++) userBlock("u$i", "Message $i"),
      call(1),
      for (var i = 40; i < 40 + below; i++) userBlock("u$i", "Message $i"),
    ];

    testWidgets("leaves a block held by its top in place scrolled up", (
      tester,
    ) async {
      final t = await pumpPhone(tester, blocks: callAbove(8));
      await scrollTo(tester, 300);
      await tester.tap(find.text("1 step"));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(ToolCallCard));
      await tester.pumpAndSettle();
      double read() => topOf(tester, "1 step");
      final top = read();
      expect(await slide(tester, opening, read), all(top));

      // What is under its header grows.
      t.apply(BlocksUpdate(chat: "a", blocks: [call(6)]));
      await settle(tester);
      expect(read(), closeTo(top, 0.5));
      expect(await slide(tester, closing, read), all(top));
    });

    testWidgets("moves a block held by its top with the input box at the "
        "bottom", (tester) async {
      await pumpPhone(tester, blocks: callAbove(3));
      // Opened, then closed, which leaves the list at the bottom.
      for (var i = 0; i < 2; i++) {
        await tester.tap(find.text("1 step"));
        await tester.pumpAndSettle();
      }
      double read() {
        expect(position(tester).pixels, 0.0);
        return inputBottom(tester) - topOf(tester, "1 step");
      }

      final gap = read();
      expect(await slide(tester, opening, read), all(gap));
      expect(await slide(tester, closing, read), all(gap));
    });

    testWidgets("open on a page over the chat, leaves the chat where it was", (
      tester,
    ) async {
      await pumpPhone(tester);
      await scrollUp(tester, 400);
      double read() => topOf(tester, "Message 54");
      final top = read();
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push(
          MaterialPageRoute<void>(builder: (_) => const Scaffold()),
        ),
      );
      await settle(tester);
      for (final height in opening) {
        setKeyboard(tester, height);
        await tester.pump();
      }
      navigator.pop();
      await tester.pump();
      await slide(tester, closing, read);
      await settle(tester);
      expect(read(), closeTo(top, 0.5));
    });
  });
}
