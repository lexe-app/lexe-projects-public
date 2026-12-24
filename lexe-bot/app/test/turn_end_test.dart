// A turn stopped at its bound is a quiet note, whose one button goes on
// with a message of "Continue", as the composer sends a message. A failed
// turn's notice, or one of no answer, runs the turn again from its message
// while it ends the chat. A turn that ends on a thought alone has no answer.
// One cut off at the model's limit is a quiet note with no button.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatUpdate,
        ChatView,
        CutTurnOutcome,
        FailedTurnOutcome,
        NoAnswerTurnOutcome,
        RegenerateIntent,
        RunView,
        SendIntent,
        StepsTurnOutcome,
        TurnEndBlockContent;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show ErrorCallout;

import 'fake.dart' show startFake, until, untilShown;
import 'fixtures.dart';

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

void main() {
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

  testWidgets("a turn cut off says so whole on a phone, with no button", (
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
    expect(find.text("Continue"), findsNothing);
    expect(find.text("Try again"), findsNothing);

    // Over several lines, none of them cut short.
    final shown = tester.renderObject<RenderParagraph>(
      find.descendant(of: words, matching: find.byType(RichText)),
    );
    expect(shown.didExceedMaxLines, isFalse);
    const twoLines = 2 * Fonts.size200;
    expect(tester.getSize(words).height, greaterThanOrEqualTo(twoLines));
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
