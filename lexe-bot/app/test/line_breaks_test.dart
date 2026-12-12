// A line that a model writes on a row of its own is a line of its own in a
// chat: in a reply, its reasoning and a summary. A file draws it as
// CommonMark has it, as a space: see `files_test.dart`.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        MdBlock,
        ParagraphMdBlock,
        ReasoningBlockContent,
        SoftBreakInline,
        SummaryBlockContent,
        TextInline;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart';

/// "1", "2" and "3", each on a row of its own in the source.
const List<MdBlock> counted = [
  ParagraphMdBlock(
    inlines: [
      TextInline(text: "1"),
      SoftBreakInline(),
      TextInline(text: "2"),
      SoftBreakInline(),
      TextInline(text: "3"),
    ],
  ),
];

void main() {
  testWidgets("a chat draws each line on a line of its own", (tester) async {
    final t = TestStore()..signIn();
    t.openChat(const [
      Block(
        key: "reasoning",
        at: 2,
        content: ReasoningBlockContent(
          node: "n1",
          markdown: counted,
          streaming: false,
        ),
      ),
      Block(
        key: "reply",
        at: 2,
        content: AssistantBlockContent(
          node: "n1",
          markdown: counted,
          streaming: false,
          model: "deepseek-v4.1-flash",
        ),
      ),
      Block(
        key: "summary",
        at: 3,
        content: SummaryBlockContent(node: "n2", markdown: counted),
      ),
    ]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    await tester.tap(find.text("Reasoning"));
    await tester.tap(find.text("Earlier messages, summarized"));
    await tester.pumpAndSettle();

    expect(find.text("1\n2\n3", findRichText: true), findsNWidgets(3));
    expect(find.text("1 2 3", findRichText: true), findsNothing);
  });
}
