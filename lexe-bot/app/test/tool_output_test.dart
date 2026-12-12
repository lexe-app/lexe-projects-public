// A tool call's output keeps its lines, however long, and scrolls sideways.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show RunView, TextOutputPart, ToolCallBlockContent, ToolStatus, ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, ToolCallCard;
import 'package:lexe_bot/widget/components.dart' show SidewaysScroll;

import 'fixtures.dart';

const uname =
    "Linux cloud 6.12.48 #1-NixOS SMP PREEMPT_DYNAMIC Thu Sep 18 13:00:00 "
    "UTC 2026 x86_64 GNU/Linux\n";

void main() {
  testWidgets("a long line of output stays one line, cut by a fade", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Center(
            child: SizedBox(
              width: 360,
              child: ToolCallCard(
                call: const ToolCallBlockContent(
                  node: "n-call",
                  name: "shell",
                  title: ToolTitle(action: "Ran", detail: "uname -a"),
                  input: '{"command": "uname -a"}',
                  status: ToolStatus.done,
                  output: [TextOutputPart(text: uname)],
                  watch: false,
                ),
                actions: BlockActions(
                  dispatch: t.store.dispatch,
                  send: (_) {},
                  picture: t.store.picture,
                  blocks: t.store.blocks,
                  models: t.store.models,
                  homes: t.store.homes,
                  modelName: t.store.modelName,
                  chat: "a",
                  run: RunView.idle,
                  onEdit: (_) {},
                  onCredits: () {},
                  onMemory: () {},
                  onFile: (_) {},
                  onBrowser: ({required control}) {},
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.textContaining("uname -a"));
    await tester.pumpAndSettle();

    // Wider than the card, so not wrapped.
    final output = find.text(uname);
    expect(tester.getSize(output).width, greaterThan(360));

    // In a sideways scroll, whose right edge fades while there is more.
    final scroll = find.ancestor(
      of: output,
      matching: find.byType(SidewaysScroll),
    );
    expect(scroll, findsOneWidget);
    expect(
      find.descendant(of: scroll, matching: find.byType(ShaderMask)),
      findsOneWidget,
    );
  });
}
