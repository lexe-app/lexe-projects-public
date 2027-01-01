// A turn stopped at its bound is a quiet note, whose one button goes on
// with a message of "Continue", as the composer sends a message. A failed
// turn's notice, or one of no answer, runs the turn again from its message
// while it ends the chat. A turn that ends on a thought alone has no answer.
// One cut off at the model's limit is a quiet note, whose one button goes on
// with no message of the user's, and which shows what the request cost where
// no reply or steps do. The note stays where it is as its button goes. A
// message that a client sent for the user to go on from it shows no bubble,
// and no gap.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        BlockContent,
        Branches,
        ChatUpdate,
        ChatView,
        ContinueIntent,
        CutTurnOutcome,
        FailedTurnOutcome,
        HomesUpdate,
        NoAnswerTurnOutcome,
        NoCreditTurnOutcome,
        ParagraphMdBlock,
        PendingSendBlockContent,
        ReasoningBlockContent,
        RegenerateIntent,
        RunView,
        SendIntent,
        ShowBranchIntent,
        StepsTurnOutcome,
        TextInline,
        TurnEndBlockContent,
        UserBlockContent,
        WakeStep,
        WakingHomeState;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart'
    show CostSplit, ErrorCallout, cutOff;
import 'package:lexe_bot/widget/components.dart' show Spinner;

import 'fake.dart' show drawUntil, startFake, until, untilShown;
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;
import 'stack_test.dart' show call, thought;

/// The end of a turn stopped at its bound.
const Block stopped = Block(
  key: "end",
  at: 3,
  content: TurnEndBlockContent(outcome: StepsTurnOutcome(steps: 200)),
);

const String note = "Stopped after 200 steps.";

/// The end of a turn done with nothing to show.
const Block unanswered = Block(
  key: "end",
  at: 3,
  content: TurnEndBlockContent(outcome: NoAnswerTurnOutcome()),
);

/// The end of a turn cut off at the model's limit.
const Block cut = Block(
  key: "end",
  at: 3,
  content: TurnEndBlockContent(outcome: CutTurnOutcome()),
);

/// The end of a turn that failed.
const Block failed = Block(
  key: "end",
  at: 3,
  content: TurnEndBlockContent(
    outcome: FailedTurnOutcome(message: "The model is down"),
  ),
);

/// Chat `a`'s page, showing `blocks`, while its turn is in `run`.
Future<TestStore> pumpChat(
  WidgetTester tester,
  List<Block> blocks, {
  RunView run = RunView.idle,
}) async {
  final t = TestStore()..signIn();
  t.openChat(blocks);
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

/// The note's buttons.
Finder buttons() => find.descendant(
  of: find.ancestor(of: find.text(note), matching: find.byType(Wrap)),
  matching: find.bySubtype<ButtonStyleButton>(),
);

/// The Continue that the user can press.
Finder shownContinue() =>
    find.widgetWithText(OutlinedButton, "Continue").hitTestable();

/// A message on its way, which a client sent to go on from a turn cut off.
const Block goingOn = Block(
  key: "send",
  content: PendingSendBlockContent(
    text: "Continue",
    shown: [],
    attachments: [],
    continues: true,
  ),
);

/// The thought `t2` while it streams.
const Block thinking = Block(
  key: "t2",
  content: ReasoningBlockContent(
    node: "n-t2",
    markdown: [
      ParagraphMdBlock(inlines: [TextInline(text: "Which")]),
    ],
    streaming: true,
  ),
);

void main() {
  for (final size in const [Size(390, 844), Size(320, 568)]) {
    for (final (name, message, label, outcome) in const [
      (
        "failed",
        "Slack isn't connected on this computer.",
        "Try again",
        FailedTurnOutcome(message: "Slack isn't connected on this computer."),
      ),
      (
        "no credit",
        "Credits ran out before this reply was done.",
        "See your credit",
        NoCreditTurnOutcome(
          message: "Credits ran out before this reply was done.",
        ),
      ),
    ]) {
      testWidgets(
        "a $name turn's notice splits no word at ${size.width} points",
        (tester) async {
          await phone(tester, size: size);
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          await pumpChat(tester, [
            userBlock("u", "Tidy up"),
            Block(
              key: "end",
              at: 3,
              content: TurnEndBlockContent(outcome: outcome),
            ),
          ]);
          final text = find.text(message);
          final button = find.widgetWithText(OutlinedButton, label);
          // A small phone has too little room beside the button.
          if (size.width == 390) {
            expect(
              tester.getTopLeft(button).dx,
              greaterThan(tester.getBottomRight(text).dx),
            );
          } else {
            expect(
              tester.getTopLeft(button).dy,
              greaterThan(tester.getBottomLeft(text).dy),
            );
          }

          tester.platformDispatcher.textScaleFactorTestValue = 3.12;
          await tester.pumpAndSettle();
          expect(
            tester.getTopLeft(button).dy,
            greaterThan(tester.getBottomLeft(text).dy),
          );
          final paragraph = tester.renderObject<RenderParagraph>(
            find.descendant(of: text, matching: find.byType(RichText)),
          );
          for (final word in RegExp(r"\S+").allMatches(message)) {
            expect(
              paragraph.getBoxesForSelection(
                TextSelection(baseOffset: word.start, extentOffset: word.end),
              ),
              hasLength(1),
              reason: word[0],
            );
          }
          final callout = tester.getRect(find.byType(ErrorCallout));
          expect(
            tester.getRect(button).right,
            lessThanOrEqualTo(callout.right),
          );
          await tester.ensureVisible(button);
          await tester.pumpAndSettle();
          expect(button.hitTestable(), findsOne);
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }

  testWidgets("is a quiet note whose one button sends Continue once", (
    tester,
  ) async {
    final t = await pumpChat(tester, [userBlock("u", "Tidy up"), stopped]);
    expect(find.text(note), findsOne);
    expect(find.byType(ErrorCallout), findsNothing);
    expect(find.text("Try again"), findsNothing);
    expect(buttons(), findsOne);
    expect(
      find.descendant(of: buttons(), matching: find.text("Continue")),
      findsOne,
    );

    // Two taps before the store's update, as a double tap can be, send once,
    // and the button goes dead.
    await tester.tap(buttons());
    await tester.tap(buttons());
    final sends = t.dispatched.whereType<SendIntent>();
    expect(sends, [const SendIntent(chat: "a", text: "Continue")]);
    await tester.pump();
    expect(tester.widget<ButtonStyleButton>(buttons()).enabled, isFalse);
  });

  testWidgets("has no button once the chat goes on past it", (tester) async {
    await pumpChat(tester, [
      userBlock("u", "Tidy up"),
      stopped,
      userBlock("u2", "Continue"),
    ]);
    expect(find.text(note), findsOne);
    expect(buttons(), findsNothing);
  });

  testWidgets("a turn cut off says so whole on a phone, over its button", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(390, 844) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    await pumpChat(tester, [userBlock("u", "Tidy up"), cut]);
    expect(tester.takeException(), isNull);
    final words = find.text(
      "The model reached its reply limit before it finished. "
      "Its thinking counts toward that limit.",
    );
    expect(words, findsOne);
    expect(find.byType(ErrorCallout), findsNothing);
    expect(shownContinue(), findsOne);
    expect(
      tester.getTopLeft(shownContinue()).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(words).dy),
    );
    expect(find.text("Try again"), findsNothing);

    // Over several lines, none of them cut short.
    final shown = tester.renderObject<RenderParagraph>(
      find.descendant(of: words, matching: find.byType(RichText)),
    );
    expect(shown.didExceedMaxLines, isFalse);
    const twoLines = 2 * Fonts.size200;
    expect(tester.getSize(words).height, greaterThanOrEqualTo(twoLines));
  });

  testWidgets("a turn cut off goes on once from its button, with no message "
      "of the user's", (tester) async {
    final t = await pumpChat(tester, [userBlock("u", "Tidy up"), cut]);

    // Two taps before the store's update, as a double tap can be.
    await tester.tap(shownContinue());
    await tester.tap(shownContinue());
    expect(t.dispatched.whereType<ContinueIntent>(), [
      const ContinueIntent(chat: "a"),
    ]);
    expect(t.dispatched.whereType<SendIntent>(), isEmpty);
    await tester.pump();
    expect(tester.widget<OutlinedButton>(shownContinue()).enabled, isFalse);
  });

  testWidgets("going on from a turn cut off shows the chat's end", (
    tester,
  ) async {
    final t = await pumpChat(tester, [
      for (var i = 0; i < 30; i++) userBlock("u$i", "Message $i"),
      cut,
    ]);
    final position = tester
        .state<ScrollableState>(
          find
              .descendant(
                of: find.byType(BlockListView),
                matching: find.byType(Scrollable),
              )
              .first,
        )
        .position;
    // Up a little, with the button still in view.
    position.jumpTo(20);
    await tester.pumpAndSettle();
    await tester.tap(shownContinue());
    await tester.pumpAndSettle();
    expect(t.dispatched.whereType<ContinueIntent>(), hasLength(1));
    expect(position.pixels, 0);
  });

  testWidgets("only the turn cut off that ends the chat has Continue", (
    tester,
  ) async {
    const again = Block(
      key: "end2",
      at: 6,
      content: TurnEndBlockContent(outcome: CutTurnOutcome()),
    );
    final first = [userBlock("u", "Tidy up"), cut];
    final t = await pumpChat(tester, [
      ...first,
      userBlock("u2", "Continue", continues: true),
      thought("t"),
      again,
    ]);
    expect(find.text(cutOff), findsExactly(2));
    expect(find.text("Continue"), findsOne);
    expect(
      tester.getTopLeft(shownContinue()).dy,
      greaterThan(tester.getBottomLeft(find.text(cutOff).last).dy),
    );

    t.openChat([...first, userBlock("u2", "Never mind")]);
    await tester.pumpAndSettle();
    expect(find.text(cutOff), findsOne);
    expect(find.text("Continue"), findsNothing);
  });

  for (final (size, platform, scale) in const [
    (Size(390, 844), TargetPlatform.android, 1.0),
    (Size(390, 844), TargetPlatform.android, 1.5),
    (Size(1280, 800), TargetPlatform.macOS, 1.0),
  ]) {
    testWidgets(
      "a turn cut off keeps its note and cost where they are as its button "
      "goes and a thought comes, at $size with text at $scale",
      (tester) async {
        await phone(tester, size: size);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final semantics = tester.ensureSemantics();
        final before = [
          userBlock("u", "Tidy up", cost: researchCost),
          thought("t"),
          cut,
        ];
        final t = await pumpChat(tester, before);
        final figure = find.text("Reply cost");
        List<Rect> places() => [
          tester.getRect(find.text(cutOff)),
          tester.getRect(figure),
        ];
        final placed = places();
        final [words, cost] = placed;
        final button = tester.getRect(shownContinue());
        expect(button.left, words.left);
        expect(button.top, greaterThanOrEqualTo(cost.bottom));
        expect(find.semantics.byLabel("Continue"), findsOne);

        // On its way, then sent, and then as the next thought streams, which
        // takes just the room that the button left, and once it is finished.
        final sent = userBlock("u2", "Continue", continues: true);
        for (final next in [
          [goingOn],
          [sent],
          [sent, thinking],
          [sent, thought("t2")],
        ]) {
          t.openChat([...before, ...next]);
          // The streaming thought's spinner never settles.
          await tester.pump();
          await tester.pump(const Duration(seconds: 1));
          expect(places(), placed, reason: "$next");
          final streams = next.contains(thinking);
          expect(find.text("Thinking"), streams ? findsOne : findsNothing);
          expect(find.byType(Spinner), streams ? findsOne : findsNothing);
          expect(find.text("Continue"), findsNothing);
          expect(find.semantics.byLabel("Continue"), findsNothing);
        }
        expect(find.text("Reasoning"), findsExactly(2));
        semantics.dispose();
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }

  testWidgets("a turn cut off has Continue again if the message that went on "
      "from it goes", (tester) async {
    final before = [userBlock("u", "Tidy up"), cut];
    final t = await pumpChat(tester, before);
    await tester.tap(shownContinue());
    await tester.pump();
    t.openChat([...before, goingOn]);
    await tester.pumpAndSettle();
    expect(shownContinue(), findsNothing);
    t.openChat(before);
    await tester.pumpAndSettle();
    expect(tester.widget<OutlinedButton>(shownContinue()).enabled, isTrue);
  });

  testWidgets("a message that goes on from a turn cut off has no bubble, "
      "and leaves no gap", (tester) async {
    await phone(tester, size: const Size(390, 844));
    List<Block> chat(List<Block> between) => [
      userBlock("u", "Tidy up"),
      thought("t"),
      cut,
      ...between,
      replyBlock("r", "All tidy"),
    ];
    final reply = find.text("All tidy", findRichText: true);
    double gap() {
      final note = tester.getBottomLeft(find.text(cutOff)).dy;
      return tester.getTopLeft(reply).dy - note;
    }

    final t = await pumpChat(
      tester,
      chat([userBlock("u2", "Continue", continues: true)]),
    );
    expect(tester.takeException(), isNull);
    expect(find.text(cutOff), findsOne);
    expect(reply, findsOne);
    expect(find.text("Continue"), findsNothing);
    final hidden = gap();

    // As far apart as with no message between them.
    t.openChat(chat(const []));
    await tester.pumpAndSettle();
    expect(hidden, closeTo(gap(), 0.5));

    // One that the user typed keeps its bubble.
    t.openChat(chat([userBlock("u2", "Continue")]));
    await tester.pumpAndSettle();
    expect(find.text("Continue"), findsOne);
    expect(gap(), greaterThan(hidden));
  });

  testWidgets("a message that goes on from a turn cut off shows its versions "
      "alone, if it has any", (tester) async {
    List<Block> chat(Branches? branches) => [
      userBlock("u", "Tidy up"),
      thought("t"),
      cut,
      Block(
        key: "u2",
        at: 4,
        content: UserBlockContent(
          node: "node-u2",
          text: "Continue",
          shown: const [],
          attachments: const [],
          mine: true,
          continues: true,
          branches: branches,
        ),
      ),
      replyBlock("r", "All tidy"),
    ];
    const versions = Branches(index: 1, count: 2, previous: "node-typed");
    final t = await pumpChat(tester, chat(versions));
    final count = find.text("2 / 2");
    expect(count, findsOne);
    expect(find.text("Continue"), findsNothing);
    // On the user's side.
    final middle = tester.getCenter(find.byType(ChatPane)).dx;
    expect(tester.getCenter(count).dx, greaterThan(middle));
    await tester.tap(find.byTooltip("Previous version"));
    expect(t.dispatched.whereType<ShowBranchIntent>(), [
      const ShowBranchIntent(chat: "a", node: "node-typed"),
    ]);

    t.openChat(chat(null));
    await tester.pumpAndSettle();
    expect(find.byTooltip("Previous version"), findsNothing);
    expect(find.text("Continue"), findsNothing);
  });

  testWidgets("a message on its way that goes on from a turn cut off shows "
      "only a wait that says more than that it is being sent", (tester) async {
    Block sending({required bool continues}) => Block(
      key: "send",
      content: PendingSendBlockContent(
        text: "Continue",
        shown: const [],
        attachments: const [],
        continues: continues,
      ),
    );
    final before = [userBlock("u", "Tidy up"), thought("t"), cut];
    final t = await pumpChat(tester, before);
    final place = tester.getRect(find.text(cutOff));

    // Only being sent, it shows nothing, and the button's room stays, so the
    // note stays where it was.
    t.openChat([...before, sending(continues: true)]);
    await tester.pumpAndSettle();
    expect(tester.getRect(find.text(cutOff)), place);
    expect(find.text("Continue"), findsNothing);
    expect(find.text("Sending"), findsNothing);

    // One that the user typed has its bubble, and says that it is being sent.
    t.openChat([...before, sending(continues: false)]);
    await tester.pumpAndSettle();
    expect(find.text("Continue"), findsOne);
    expect(find.text("Sending"), findsOne);

    t.openChat([...before, sending(continues: true)]);
    t.apply(
      HomesUpdate(
        homes: cloudIn(const WakingHomeState(step: WakeStep.starting)),
      ),
    );
    await tester.pump();
    expect(find.text("Waiting for Cloud to wake"), findsOne);
    expect(find.text("Continue"), findsNothing);
  });

  testWidgets("a turn cut off in its first thought shows its cost with the "
      "note, which opens to its split", (tester) async {
    await phone(tester, size: const Size(390, 844));
    await pumpChat(tester, [
      userBlock("u", "Tidy up", cost: researchCost),
      thought("t"),
      cut,
    ]);
    final figure = find.text("Reply cost");
    expect(figure, findsOne);
    expect(
      tester.getTopLeft(figure).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(find.text(cutOff)).dy),
    );
    final shown = tester.renderObject<RenderParagraph>(
      find.descendant(of: figure, matching: find.byType(RichText)),
    );
    expect(shown.didExceedMaxLines, isFalse);

    await tester.tap(figure);
    await tester.pumpAndSettle();
    final split = find.text("150 credits for searches and 17 for the model.");
    expect(split, findsOne);
    expect(tester.takeException(), isNull);

    // Both start where the note's words do, on a phone and in a wide window.
    for (final size in const [Size(390, 844), Size(1280, 800)]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      final words = tester.getTopLeft(find.text(cutOff)).dx;
      expect(tester.getTopLeft(figure).dx, words, reason: "$size");
      expect(tester.getTopLeft(split).dx, words, reason: "$size");
    }

    await tester.tap(figure);
    await tester.pumpAndSettle();
    expect(find.byType(CostSplit), findsNothing);
  });

  for (final (where, work, figure) in [
    ("its steps", [call("a", "Standup"), thought("t")], "1 step"),
    ("its reply", [thought("t"), replyBlock("r", "On it")], "Reply cost"),
    ("its note", [thought("t")], "Reply cost"),
  ]) {
    testWidgets("a turn cut off keeps its cost with $where while the message "
        "that goes on from it is on its way", (tester) async {
      final before = [
        userBlock("u", "Tidy up", cost: researchCost),
        ...work,
        cut,
      ];
      const send = Block(
        key: "send",
        content: PendingSendBlockContent(
          text: "Continue",
          shown: [],
          attachments: [],
          continues: true,
        ),
      );
      // The chat runs as soon as the message is on its way.
      await pumpChat(tester, [...before, send], run: RunView.queued);
      expect(find.text("Sending"), findsNothing);
      final estimate = find.text(figure);
      expect(estimate, findsOne);
      expect(find.textContaining("167 credits"), findsNothing);
      await tester.tap(estimate);
      await tester.pump();
      expect(find.textContaining("About 167 credits"), findsOne);
    });
  }

  testWidgets("a turn stopped in its first thought shows no cost", (
    tester,
  ) async {
    await pumpChat(tester, [
      userBlock("u", "Tidy up", cost: researchCost),
      thought("t"),
      stopped,
    ]);
    expect(find.text(note), findsOne);
    expect(find.textContaining("167 credits"), findsNothing);
  });

  testWidgets("a failure says why, and tries its message again", (
    tester,
  ) async {
    final t = await pumpChat(tester, [userBlock("u", "Tidy up"), failed]);
    final callout = find.byType(ErrorCallout);
    expect(
      find.descendant(of: callout, matching: find.text("The model is down")),
      findsOne,
    );
    await tester.tap(
      find.descendant(of: callout, matching: find.text("Try again")),
    );
    expect(t.dispatched.whereType<RegenerateIntent>(), [
      const RegenerateIntent(chat: "a", node: "node-u"),
    ]);
  });

  testWidgets("a turn with no answer says so, and tries its message again", (
    tester,
  ) async {
    final t = await pumpChat(tester, [userBlock("u", "Tidy up"), unanswered]);
    final callout = find.byType(ErrorCallout);
    expect(
      find.descendant(of: callout, matching: find.text("No answer came back.")),
      findsOne,
    );
    await tester.tap(
      find.descendant(of: callout, matching: find.text("Try again")),
    );
    expect(t.dispatched.whereType<RegenerateIntent>(), [
      const RegenerateIntent(chat: "a", node: "node-u"),
    ]);
  });

  testWidgets("a turn with no answer has no Try again once the chat goes on", (
    tester,
  ) async {
    await pumpChat(tester, [
      userBlock("u", "Tidy up"),
      unanswered,
      userBlock("u2", "Again"),
    ]);
    expect(find.text("No answer came back."), findsOne);
    expect(find.text("Try again"), findsNothing);
  });

  testWidgets("on the fake, a turn that ends on a thought alone says so "
      "under the thought, and tries its message again", (tester) async {
    final store = (await tester.runAsync(() async {
      final store = startFake("signed_in");
      await until(() => store.chats.value.isNotEmpty);
      return store;
    }))!;
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: store)),
      ),
    );

    // The fake's agent only thinks about a message with "ponder" in it.
    store.dispatch(const SendIntent(text: "Ponder it over"));
    final notice = find.text("No answer came back.");
    await untilShown(tester, notice);
    final thought = find.text("Reasoning");
    expect(thought, findsOne);
    expect(
      tester.getTopLeft(notice).dy,
      greaterThan(tester.getTopLeft(thought).dy),
    );

    // A second version, which thinks alone too.
    await tester.tap(find.widgetWithText(OutlinedButton, "Try again"));
    await untilShown(tester, find.text("2 / 2"));
    expect(notice, findsOne);
  });

  testWidgets("on the fake, a turn cut off goes on under its note, with no "
      "message of the user's", (tester) async {
    // Tall enough for the note to stay in view above a long reply.
    await phone(tester, size: const Size(800, 3000));
    final store = (await tester.runAsync(() async {
      final store = startFake("cut_thinking");
      await until(() => store.chats.value.isNotEmpty);
      final chat = store.chats.value.firstWhere(
        (chat) => chat.title == "Launch plan page",
      );
      store.openChat(chat.id);
      await until(() => store.chat.value?.id == chat.id);
      return store;
    }))!;
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: store)),
      ),
    );
    await untilShown(tester, shownContinue());
    Iterable<BlockContent> contents() =>
        store.blocks.keys.map((key) => store.blocks[key].value.content);
    expect(contents().whereType<AssistantBlockContent>(), isEmpty);

    await tester.tap(shownContinue());
    await drawUntil(
      tester,
      () =>
          store.chat.value?.run == RunView.idle &&
          contents().lastOrNull is AssistantBlockContent,
      what: "the reply that goes on from the turn",
    );
    final [_, sent] = contents().whereType<UserBlockContent>().toList();
    expect(sent.continues, isTrue);
    expect(find.text(cutOff), findsOne);
    expect(find.text("Continue"), findsNothing);
  });

  testWidgets("a failure's Try again is offered while a turn runs, which "
      "its home stops first", (tester) async {
    await pumpChat(tester, [
      userBlock("u", "Tidy up"),
      failed,
    ], run: RunView.thinking);
    final button = find.ancestor(
      of: find.text("Try again"),
      matching: find.bySubtype<ButtonStyleButton>(),
    );
    expect(tester.widget<ButtonStyleButton>(button).enabled, isTrue);
  });
}
