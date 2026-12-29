// A tool call's output keeps its lines, however long, and scrolls sideways,
// until the user wraps them.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show RunView, TextOutputPart, ToolCallBlockContent, ToolStatus, ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, ToolCallCard;
import 'package:lexe_bot/widget/components.dart' show SidewaysScroll;

import 'fixtures.dart';

const uname =
    "Linux cloud 6.12.48 #1-NixOS SMP PREEMPT_DYNAMIC Thu Sep 18 13:00:00 "
    "UTC 2026 x86_64 GNU/Linux\n";

/// The card of `uname -a`, 360 wide, opened.
Future<void> pumpCard(WidgetTester tester) async {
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
                effects: [],
                watch: false,
              ),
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
      ),
    ),
  );
  await tester.tap(find.textContaining("uname -a"));
  await tester.pumpAndSettle();
}

/// The output's switch that wraps its lines.
final wrap = find.widgetWithIcon(IconButton, LxIcons.wrap);

void main() {
  testWidgets("a long line of output stays one line, cut by a fade", (
    tester,
  ) async {
    await pumpCard(tester);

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

  testWidgets("a long line of output wraps, and scrolls again, as the user "
      "switches; the short input has no switch", (tester) async {
    await pumpCard(tester);
    final output = find.text(uname);
    // The output's alone.
    expect(wrap, findsOneWidget);
    expect(find.byTooltip("Wrap long lines"), findsOneWidget);
    expect(tester.widget<IconButton>(wrap).isSelected, isFalse);

    await tester.tap(wrap);
    await tester.pumpAndSettle();
    expect(tester.getSize(output).width, lessThanOrEqualTo(360));
    expect(
      find.ancestor(of: output, matching: find.byType(SidewaysScroll)),
      findsNothing,
    );
    expect(find.byType(ShaderMask), findsNothing);
    expect(tester.widget<IconButton>(wrap).isSelected, isTrue);

    await tester.tap(wrap);
    await tester.pumpAndSettle();
    expect(tester.getSize(output).width, greaterThan(360));
    expect(tester.widget<IconButton>(wrap).isSelected, isFalse);
  });

  testWidgets("wrapped output copies as it is", (tester) async {
    final copied = copies(tester);
    await pumpCard(tester);
    await tester.tap(wrap);
    await tester.pumpAndSettle();

    // Input's, then the output's.
    await tester.tap(find.byTooltip("Copy").last);
    await tester.pumpAndSettle();
    expect(copied, [uname]);
  });
}
