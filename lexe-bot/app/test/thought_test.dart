// An opened thought scrolls on its own once it is too tall. It follows its
// text while the agent thinks, unless the user scrolled up.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show Block, ParagraphMdBlock, ReasoningBlockContent, TextInline;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show FadedEdges;

import 'fixtures.dart';

/// A thought of `count` paragraphs.
Block thought(int count, {required bool streaming}) => Block(
  key: "t",
  at: 1,
  content: ReasoningBlockContent(
    node: "t",
    markdown: [
      for (var i = 1; i <= count; i++)
        ParagraphMdBlock(inlines: [TextInline(text: "Step $i of the plan")]),
    ],
    streaming: streaming,
  ),
);

/// Shows the thought in a chat, opened.
Future<TestStore> open(WidgetTester tester, Block block) async {
  final t = TestStore()..signIn();
  t.openChat([block]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  await tester.tap(find.textContaining(RegExp("^(Thinking|Reasoning)\$")));
  await settle(tester);
  return t;
}

/// Long enough to open and to draw what came. A thinking line never settles.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 10; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

final Finder box = find.descendant(
  of: find.byType(FadedEdges),
  matching: find.byType(SingleChildScrollView),
);

ScrollPosition position(WidgetTester tester) =>
    tester.widget<SingleChildScrollView>(box).controller!.position;

void main() {
  testWidgets("a short thought is as tall as its text", (tester) async {
    await open(tester, thought(2, streaming: false));
    expect(tester.getSize(box).height, lessThan(320));
    expect(position(tester).maxScrollExtent, 0);
    expect(find.byType(ShaderMask), findsNothing);
  });

  testWidgets("a long thought opens at its top and scrolls", (tester) async {
    await open(tester, thought(60, streaming: false));
    expect(tester.getSize(box).height, 320);
    expect(position(tester).pixels, 0);
    expect(find.byType(ShaderMask), findsOne);

    await tester.drag(box, const Offset(0, -200));
    await settle(tester);
    expect(position(tester).pixels, greaterThan(100));
  });

  testWidgets("it follows the text while the agent thinks", (tester) async {
    final t = await open(tester, thought(3, streaming: true));
    for (final count in [20, 40]) {
      t.openChat([thought(count, streaming: true)]);
      await settle(tester);
      expect(position(tester).maxScrollExtent, greaterThan(0));
      expect(position(tester).extentAfter, 0);
    }

    // The user scrolls up, and is left there.
    await tester.drag(box, const Offset(0, 200));
    await settle(tester);
    final at = position(tester).pixels;
    t.openChat([thought(60, streaming: true)]);
    await settle(tester);
    expect(position(tester).pixels, at);
    expect(position(tester).extentAfter, greaterThan(200));

    // Back at the end, the last words of the thought show too.
    position(tester).jumpTo(position(tester).maxScrollExtent);
    t.openChat([thought(80, streaming: false)]);
    await settle(tester);
    expect(position(tester).extentAfter, 0);
  });
}
