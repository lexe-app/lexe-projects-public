// A question's card: a button per option while it waits, which sends the
// option's text once; the pick marked once answered.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweredQuestionState,
        QuestionBlockContent,
        QuestionState,
        RunView,
        WaitingQuestionState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, QuestionCard;

import 'fixtures.dart';

const List<String> sizes = ["Small", "Medium", "Large"];

/// The card of a question of which size, in `state`, while the chat's run
/// is `run`; each send goes into `sent`.
Future<void> pumpCard(
  WidgetTester tester, {
  QuestionState state = const WaitingQuestionState(),
  RunView run = RunView.idle,
  List<String>? sent,
}) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: QuestionCard(
          question: QuestionBlockContent(
            call: "n-call",
            question: "Which size?",
            options: sizes,
            state: state,
          ),
          actions: BlockActions(
            dispatch: t.store.dispatch,
            send: (text) => sent?.add(text),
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
}

/// The button of `option`.
Finder button(String option) =>
    find.ancestor(of: find.text(option), matching: find.byType(OutlinedButton));

/// Whether each option's button can be pressed.
List<bool> live(WidgetTester tester) => [
  for (final option in sizes)
    tester.widget<OutlinedButton>(button(option)).enabled,
];

void main() {
  testWidgets("shows the question over a live button per option", (
    tester,
  ) async {
    await pumpCard(tester);
    expect(find.text("Which size?"), findsOne);
    expect(live(tester), [true, true, true]);
    final question = tester.getBottomLeft(find.text("Which size?")).dy;
    expect(tester.getTopLeft(button("Small")).dy, greaterThan(question));
    // Stacked, one under another.
    expect(
      tester.getTopLeft(button("Medium")).dy,
      greaterThan(tester.getBottomLeft(button("Small")).dy),
    );
  });

  testWidgets("says that an option is a reply, until it is answered", (
    tester,
  ) async {
    await pumpCard(tester);
    final lead = find.text("Reply with:");
    expect(
      tester.getTopLeft(button("Small")).dy,
      greaterThan(tester.getBottomLeft(lead).dy),
    );

    await pumpCard(tester, state: const AnsweredQuestionState(picked: 0));
    expect(lead, findsNothing);
  });

  testWidgets("sends an option's text once, and its buttons die at the tap", (
    tester,
  ) async {
    final sent = <String>[];
    await pumpCard(tester, sent: sent);
    await tester.tap(button("Medium"));
    await tester.pump();
    await tester.tap(button("Large"), warnIfMissed: false);
    await tester.pump();
    expect(sent, ["Medium"]);
    expect(live(tester), [false, false, false]);
  });

  testWidgets("is dead while a turn runs", (tester) async {
    final sent = <String>[];
    await pumpCard(tester, run: RunView.thinking, sent: sent);
    await tester.tap(button("Small"), warnIfMissed: false);
    await tester.pump();
    expect(sent, isEmpty);
    expect(live(tester), [false, false, false]);
  });

  testWidgets("marks the option answered, and none once answered otherwise", (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await pumpCard(tester, state: const AnsweredQuestionState(picked: 2));
    expect(live(tester), [false, false, false]);
    expect(find.byIcon(LxIcons.approve), findsOne);
    expect(tester.getSemantics(button("Large")), isSemantics(isSelected: true));
    expect(
      tester.getSemantics(button("Small")),
      isSemantics(isSelected: false),
    );

    await pumpCard(tester, state: const AnsweredQuestionState(picked: null));
    expect(live(tester), [false, false, false]);
    expect(find.byIcon(LxIcons.approve), findsNothing);
    expect(
      tester.getSemantics(button("Large")),
      isSemantics(isSelected: false),
    );
    handle.dispose();
  });
}
