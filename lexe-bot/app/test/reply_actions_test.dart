// A reply's actions are under its turn's last reply, a fork and a report in
// a menu. They show under the chat's last reply, and under another on hover,
// on keyboard focus, on a tap of the reply, or while the menu or the cost's
// lines are open; hidden, they keep their semantics. A reply names its model
// only where the chat is set to another, and a turn's last reply, after it,
// what the request cost where no steps say so, opening to its lines, which a
// call logged later raises in place.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show Block, BlocksUpdate, CostView, EffectBlockContent, RunView;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, HoverActions;

import 'fixtures.dart';

/// Two turns, on a phone's platform, in a chat set to `chatModel`, and
/// `after` the last reply, the last turn's request having cost `cost`.
Future<TestStore> pump(
  WidgetTester tester, {
  String? chatModel,
  List<Block> after = const [],
  CostView? cost,
}) async {
  final t = TestStore()..signIn();
  t.openChat([
    userBlock("u1", "Hi"),
    replyBlock("r1", "Hello"),
    userBlock("u2", "And?", cost: cost),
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
            onFile: (_, {folder = false}) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return t;
}

/// The reply that says `text`.
Finder reply(String text) => find.ancestor(
  of: find.text(text, findRichText: true),
  matching: find.byType(HoverActions),
);

/// The Copy of the reply that says `text`.
Finder copyOf(String text) =>
    find.descendant(of: reply(text), matching: find.byTooltip("Copy reply"));

/// The menu button of the reply that says `text`.
Finder moreOf(String text) => find.descendant(
  of: reply(text),
  matching: find.byTooltip("More for this reply"),
);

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

  testWidgets("are under a turn's last reply alone", (tester) async {
    await pump(tester, after: [replyBlock("r3", "One more thing")]);
    expect(copyOf("That's all"), findsNothing);
    expect(moreOf("That's all"), findsNothing);
    expect(copyOf("One more thing"), findsOne);
    expect(copyOf("Hello"), findsOne);
  });

  testWidgets("keep a fork and a report in a menu, and show while it is "
      "open", (tester) async {
    await pump(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.text("Hello", findRichText: true)),
    );
    await tester.pumpAndSettle();
    expect(shown(tester, "Hello"), isTrue);

    await tester.tap(moreOf("Hello"), kind: PointerDeviceKind.mouse);
    await tester.pumpAndSettle();
    // In this order.
    final tops = [
      for (final item in ["New chat from here", "Report reply"])
        tester.getTopLeft(find.text(item)).dy,
    ];
    expect(tops, [...tops]..sort());
    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle();
    expect(shown(tester, "Hello"), isTrue);

    // Closed, they hide with the pointer gone.
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(find.text("Report reply"), findsNothing);
    expect(shown(tester, "Hello"), isFalse);
    await mouse.removePointer();
  });

  testWidgets("name the model only where the chat is set to another", (
    tester,
  ) async {
    await pump(tester);
    expect(find.text("deepseek-v4.1-flash"), findsNWidgets(2));
    await pump(tester, chatModel: "deepseek-v4.1-flash");
    expect(find.text("deepseek-v4.1-flash"), findsNothing);
  });

  testWidgets("say what a request with no steps cost after the model, and "
      "open to its lines", (tester) async {
    final semantics = tester.ensureSemantics();
    const cost = CostView(
      credits: "7 credits",
      searches: 0,
      searchCredits: "0",
      modelCredits: "7",
    );
    final t = await pump(tester, cost: cost);
    final figure = find.text("about 7 credits");
    expect(figure, findsOne);
    final model = find.text("deepseek-v4.1-flash").last;
    expect(tester.getTopRight(model).dx < tester.getTopLeft(figure).dx, isTrue);
    expect(
      tester.getSemantics(find.bySemanticsLabel("about 7 credits")),
      isSemantics(
        isButton: true,
        hasExpandedState: true,
        isExpanded: false,
        hasTapAction: true,
      ),
    );

    await tester.tap(figure);
    await tester.pumpAndSettle();
    expect(find.text("About 7 credits"), findsOne);
    expect(find.text("The model: 7"), findsOne);
    expect(find.textContaining("web search"), findsNothing);

    // A call logged after the turn, as its title's, raises the figure and
    // its lines in place.
    const raised = CostView(
      credits: "8 credits",
      searches: 0,
      searchCredits: "0",
      modelCredits: "8",
    );
    final message = userBlock("u2", "And?", cost: raised);
    t.apply(BlocksUpdate(chat: "a", blocks: [message]));
    await tester.pumpAndSettle();
    expect(find.text("About 8 credits"), findsOne);
    expect(find.text("The model: 8"), findsOne);
    await tester.tap(find.text("about 8 credits"));
    await tester.pumpAndSettle();
    expect(find.text("About 8 credits"), findsNothing);
    semantics.dispose();
  });

  testWidgets("show under another reply while its cost's lines are open", (
    tester,
  ) async {
    const cost = CostView(
      credits: "7 credits",
      searches: 0,
      searchCredits: "0",
      modelCredits: "7",
    );
    await pump(
      tester,
      cost: cost,
      after: [userBlock("u3", "More?"), replyBlock("r3", "No more")],
    );
    expect(shown(tester, "That's all"), isFalse);
    await tester.tap(find.text("That's all", findRichText: true));
    await tester.pump();
    await tester.tap(find.text("about 7 credits"));
    await tester.pumpAndSettle();
    expect(find.text("About 7 credits"), findsOne);

    // A tap of the reply hides its actions, but not while the lines are
    // open, as the figure closes them.
    await tester.tap(find.text("That's all", findRichText: true));
    await tester.pump();
    expect(shown(tester, "That's all"), isTrue);
    await tester.tap(find.text("about 7 credits"));
    await tester.pumpAndSettle();
    expect(find.text("About 7 credits"), findsNothing);
    expect(shown(tester, "That's all"), isFalse);
  });

  testWidgets("say nothing of a request with no figure", (tester) async {
    await pump(tester);
    expect(find.textContaining("credit"), findsNothing);
  });
}
