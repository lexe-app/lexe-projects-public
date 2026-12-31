import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ExcerptSpan,
        HitsSearchView,
        OffSearchView,
        OpenChatIntent,
        SearchHit,
        SearchIntent,
        SearchUpdate;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/widget/chats.dart'
    show ChatSearchField, ChatTile, SearchHitTile;

import 'fake.dart';
import 'fixtures.dart';
import 'readable_text.dart' show expectReadableText;

/// The app, signed in on a wide window.
Future<TestStore> pumpApp(
  WidgetTester tester, {
  ThemeMode mode = ThemeMode.light,
}) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    LexeBotApp(store: t.store, appearance: Appearance(mode)),
  );
  await tester.pump();
  return t;
}

final Finder box = find.descendant(
  of: find.byType(ChatSearchField),
  matching: find.byType(TextField),
);

/// The core's answer to a search for `query`: `hits`, the search done.
SearchUpdate found(String query, List<SearchHit> hits) => SearchUpdate(
  search: HitsSearchView(query: query, hits: hits, more: false),
);

const SearchHit titleHit = SearchHit(
  chat: "a",
  title: "Look at my notes",
  excerpt: null,
);

const SearchHit textHit = SearchHit(
  chat: "b",
  title: "Trip",
  message: "node-flight",
  excerpt: [
    ExcerptSpan(text: "…the **flight** to ", mark: false),
    ExcerptSpan(text: "Lisbon", mark: true),
    ExcerptSpan(text: " in March", mark: false),
  ],
);

void main() {
  for (final mode in [ThemeMode.light, ThemeMode.dark]) {
    testWidgets("the field searches, and the chats found show in the list's "
        "place, each excerpt's match marked in ${mode.name}", (tester) async {
      final t = await pumpApp(tester, mode: mode);
      expect(find.byType(ChatTile), findsOneWidget);
      expectReadableText(tester);

      await tester.enterText(box, "lisbon");
      expect(t.dispatched.last, const SearchIntent(query: "lisbon"));
      t.apply(found("lisbon", [titleHit, textHit]));
      await tester.pump();
      expect(find.byType(ChatTile), findsNothing);
      expect(find.byType(SearchHitTile), findsNWidgets(2));
      expectReadableText(tester);

      // As plain text, as the core cut it, with the match marked.
      final excerpt = tester.widget<Text>(
        find
            .descendant(
              of: find.widgetWithText(SearchHitTile, "Trip"),
              matching: find.byType(Text),
            )
            .last,
      );
      final spans = (excerpt.textSpan! as TextSpan).children!.cast<TextSpan>();
      expect(
        excerpt.textSpan!.toPlainText(),
        "…the **flight** to Lisbon in March",
      );
      expect(
        [for (final span in spans) span.style?.backgroundColor != null],
        [false, true, false],
      );

      // None, in a line.
      await tester.enterText(box, "tokyo");
      t.apply(found("tokyo", []));
      await tester.pump();
      expect(find.byType(SearchHitTile), findsNothing);
      expect(find.text("No chats match."), findsOneWidget);
    });
  }

  testWidgets("Escape clears the field, and the list comes back", (
    tester,
  ) async {
    final t = await pumpApp(tester);
    await tester.enterText(box, "notes");
    t.apply(found("notes", [titleHit]));
    await tester.pump();
    expect(find.byType(ChatTile), findsNothing);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    expect(t.dispatched.last, const SearchIntent(query: ""));
    expect(tester.widget<TextField>(box).controller!.text, "");
    t.apply(const SearchUpdate(search: OffSearchView()));
    await tester.pump();
    expect(find.byType(ChatTile), findsOneWidget);
  });

  testWidgets("Escape leaves the field to an input method that is composing", (
    tester,
  ) async {
    final t = await pumpApp(tester);
    await tester.enterText(box, "lisbon");
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: "lisbon",
        selection: TextSelection.collapsed(offset: 6),
        composing: TextRange(start: 3, end: 6),
      ),
    );
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    expect(tester.widget<TextField>(box).controller!.text, "lisbon");
    expect(t.dispatched.last, const SearchIntent(query: "lisbon"));
  });

  testWidgets("the field takes the 256 characters the core searches, "
      "counting each accent apart", (tester) async {
    final t = await pumpApp(tester);
    // An `e` and a combining acute: one grapheme, two characters.
    await tester.enterText(box, "e\u0301" * 200);
    expect(t.dispatched.last, SearchIntent(query: "e\u0301" * 128));
  });

  testWidgets("a chat found opens with a tap, and the first with Enter", (
    tester,
  ) async {
    final t = await pumpApp(tester);
    await tester.enterText(box, "lisbon");
    t.apply(found("lisbon", [titleHit, textHit]));
    await tester.pump();

    // A text hit opens at its message, which the chat's list takes.
    await tester.tap(find.widgetWithText(SearchHitTile, "Trip"));
    expect(t.dispatched.last, const OpenChatIntent(chat: "b"));
    expect(t.store.jump.value, (chat: "b", key: "node-flight", mark: true));

    // A title hit at the chat's end.
    await tester.showKeyboard(box);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    expect(t.dispatched.last, const OpenChatIntent(chat: "a"));
    expect(t.store.jump.value, isNull);
  });

  test("the core finds a chat by the words of its agent's answer, without "
      "their accents, on the fake", () async {
    final store = startFake("signed_in");
    await until(() => store.chats.value.length == 3);
    store.dispatch(const SearchIntent(query: "pasteis belem"));
    await until(() => store.search.value is HitsSearchView);
    final [hit] = (store.search.value as HitsSearchView).hits;
    expect(hit.title, "Three days in Lisbon");
    expect(hit.message, isNotNull);
    final marked = [
      for (final span in hit.excerpt!)
        if (span.mark) span.text,
    ];
    expect(marked, ["Belém", "Pastéis", "Belém"]);
  });
}
