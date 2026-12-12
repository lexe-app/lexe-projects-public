import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show AsleepHomeState, HaltedHomeState, HomesUpdate, SendIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;

import 'fixtures.dart';

const suggestions = [
  "Find this week's top science news",
  "Plan a weekend in Lisbon and save it as a file",
  "Remind me every Monday at 9 to water the plants",
];

/// The app in a wide window, signed in as `t`, at a new chat.
Future<void> pumpNewChat(WidgetTester tester, TestStore t) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
}

void main() {
  testWidgets("a new chat says what it can do, and sends a suggestion as it "
      "reads", (tester) async {
    final t = TestStore()..signIn();
    await pumpNewChat(tester, t);
    expect(
      find.textContaining(
        "lexe.bot has a computer of its own, and only you can see what's on "
        "it. It can search the web, keep files, and work on a schedule.",
      ),
      findsOneWidget,
    );
    // The chips, top to bottom in this order.
    final tops = [
      for (final text in suggestions)
        tester.getTopLeft(find.widgetWithText(OutlinedButton, text)).dy,
    ];
    expect(tops, [...tops]..sort());

    // On the model picked for new chats.
    t.store.newChatModel.value = "fast";
    await tester.tap(find.text(suggestions[2]));
    expect(t.dispatched.last, SendIntent(text: suggestions[2], model: "fast"));
  });

  testWidgets("a new chat on a computer says what lexe.bot does there", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    final homes = cloudIn(const AsleepHomeState(), selected: "laptop");
    t.apply(HomesUpdate(homes: homes));
    await pumpNewChat(tester, t);
    expect(
      find.text(
        "lexe.bot works on Work laptop here, in the folders that computer "
        "shares with it. It can run programs there, keep files, and work on "
        "a schedule.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("a halted home's new chat suggests nothing", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: cloudIn(const HaltedHomeState(halt: halt))));
    await pumpNewChat(tester, t);
    expect(find.text("What should we do?"), findsOneWidget);
    for (final text in suggestions) {
      expect(find.text(text), findsNothing);
    }
  });
}
