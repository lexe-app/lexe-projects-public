// A reply's actions show under the chat's last reply, and under another on
// hover, on keyboard focus or on a tap of the reply; hidden, they keep their
// semantics. A reply names its model only where the chat is set to another.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show Block, EffectBlockContent, RunView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, HoverActions;

import 'fixtures.dart';

/// Two turns, on a phone's platform, in a chat set to `chatModel`, and
/// `after` the last reply.
Future<void> pump(
  WidgetTester tester, {
  String? chatModel,
  List<Block> after = const [],
}) async {
  final t = TestStore()..signIn();
  t.openChat([
    userBlock("u1", "Hi"),
    replyBlock("r1", "Hello"),
    userBlock("u2", "And?"),
    replyBlock("r2", "That's all"),
    ...after,
  ]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: BlockListView(
          blocks: t.store.blocks,
          actions: BlockActions(
            dispatch: t.store.dispatch,
            send: (_) {},
            picture: t.store.picture,
            report: t.store.reportReply,
            blocks: t.store.blocks,
            models: t.store.models,
            homes: t.store.homes,
            modelName: t.store.modelName,
            chat: "a",
            chatModel: chatModel,
            run: RunView.idle,
            onEdit: (_) {},
            onCredits: () {},
            onMemory: () {},
            onAbout: () {},
            onFile: (_) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// The reply that says `text`.
Finder reply(String text) => find.ancestor(
  of: find.text(text, findRichText: true),
  matching: find.byType(HoverActions),
);

/// The Copy of the reply that says `text`.
Finder copyOf(String text) =>
    find.descendant(of: reply(text), matching: find.byTooltip("Copy reply"));

/// Whether the actions of the reply that says `text` show.
bool shown(WidgetTester tester, String text) => tester
    .widget<Visibility>(
      find.ancestor(of: copyOf(text), matching: find.byType(Visibility)).first,
    )
    .visible;

void main() {
  testWidgets("show under the chat's last reply, and under another on a tap "
      "of it", (tester) async {
    await pump(tester);
    expect(shown(tester, "That's all"), isTrue);
    expect(shown(tester, "Hello"), isFalse);

    await tester.tap(find.text("Hello", findRichText: true));
    await tester.pump();
    expect(shown(tester, "Hello"), isTrue);
    await tester.tap(find.text("Hello", findRichText: true));
    await tester.pump();
    expect(shown(tester, "Hello"), isFalse);
  });

  testWidgets("show under the chat's last reply, past a block after it", (
    tester,
  ) async {
    const effect = EffectBlockContent(node: "e", what: "Paid", detail: "{}");
    await pump(
      tester,
      after: [const Block(key: "e", at: 3, content: effect)],
    );
    expect(shown(tester, "That's all"), isTrue);
  });

  testWidgets("hidden, still take the keys, which show them, and a screen "
      "reader's tap", (tester) async {
    final semantics = tester.ensureSemantics();
    await pump(tester);
    expect(
      tester.getSemantics(copyOf("Hello")),
      isSemantics(hasTapAction: true),
    );

    final icon = find.descendant(
      of: copyOf("Hello"),
      matching: find.byType(Icon),
    );
    Focus.of(tester.element(icon)).requestFocus();
    await tester.pumpAndSettle();
    expect(shown(tester, "Hello"), isTrue);
    semantics.dispose();
  });

  testWidgets("name the model only where the chat is set to another", (
    tester,
  ) async {
    await pump(tester);
    expect(find.text("deepseek-v4.1-flash"), findsNWidgets(2));
    await pump(tester, chatModel: "deepseek-v4.1-flash");
    expect(find.text("deepseek-v4.1-flash"), findsNothing);
  });
}
