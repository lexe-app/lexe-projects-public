// What each home's agent remembers, in Settings over the fake's `signed_in`:
// each home's seeded memory, and an empty one over `memory_empty`, an edit
// saved or cancelled, the count and the refusal past the limit, Clear after
// its question, which says the earlier versions are erased while lexe.bot
// erases a memory's entries, the user's edits kept under the agent's change,
// the switch off and on, and Settings opened at a home's block.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChangeAuthor,
        ChangeView,
        HomeView,
        HomesUpdate,
        Intent,
        MemoryView,
        Pays,
        SendIntent,
        SetMemoryIntent,
        SetSettingsIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/memory.dart' show changedLine, memoryCount;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'fake.dart';
import 'fixtures.dart' show TestStore, erasing, homes;

/// The fake's seeded memory of "Cloud", which its agent wrote.
const String cloudText =
    "Likes food and walking.\nVisits Lisbon for three days in March.";

/// Its memory of "Work laptop".
const String laptopText =
    "The weekly report starts from notes.md.\n"
    "Weekly reports go to team@example.com, as bullet points.";

const String placeholder =
    "Nothing yet. Your agent adds to the memory as it learns what matters, and "
    "you can write here yourself.";

const String bottomLine =
    "A chat keeps the memory it started with, so changes show only in new "
    "chats.";

/// Settings over the fake in `scenario`, `size` big (tall enough by default
/// to build all of it), opened at the memory of the home named `openAt` if
/// given, once each home's memory is read, `cloud` being that of "Cloud".
/// Each intent sent is recorded in `sent`.
Future<({ClientStore store, List<Intent> sent})> pumpSettings(
  WidgetTester tester, {
  String scenario = "signed_in",
  String cloud = cloudText,
  String? openAt,
  Size size = const Size(800, 3600),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  final store = await tester.runAsync(() async {
    final client = AppClient.fake(scenario: scenario, pays: Pays.here);
    final store = ClientStore(
      dispatch: (intent) {
        sent.add(intent);
        client.dispatch(intent: intent);
      },
      nextUpdates: client.nextUpdates,
      onClose: () {
        client.close();
        client.dispose();
      },
    );
    addTearDown(store.close);
    await until(
      () =>
          store.settings.value != null &&
          store.homes.value.length == 2 &&
          kept(store, "Cloud").text == cloud,
    );
    return store;
  });
  final memoryOf = openAt == null
      ? null
      : store!.homes.value.firstWhere((home) => home.name == openAt).id;
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: store!, onChat: (_) {}, memoryOf: memoryOf),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (store: store, sent: sent);
}

/// What the home named `name` remembers, as the store has it.
MemoryView kept(ClientStore store, String name) =>
    store.homes.value.firstWhere((home) => home.name == name).memory;

/// The block of the home named `name`.
Finder block(String name) => find.byWidgetPredicate(
  (widget) => widget is HomeMemory && widget.home.name == name,
);

Finder inBlock(String name, Finder finder) =>
    find.descendant(of: block(name), matching: finder);

/// The text in the field of the home named `name`.
String fieldText(WidgetTester tester, String name) => tester
    .widget<TextField>(inBlock(name, find.byType(TextField)))
    .controller!
    .text;

/// Types `text` in the field of the home named `name`, in place of what it
/// held.
Future<void> type(WidgetTester tester, String name, String text) async {
  await tester.enterText(inBlock(name, find.byType(TextField)), text);
  await tester.pump();
}

/// The labels of the buttons in the block of the home named `name`.
List<String> buttons(WidgetTester tester, String name) => [
  for (final button in tester.widgetList<ButtonStyleButton>(
    inBlock(name, find.bySubtype<ButtonStyleButton>()),
  ))
    (button.child! as Text).data!,
];

/// The button labelled `label`, of whatever kind.
Finder buttonNamed(String label) => find.ancestor(
  of: find.text(label),
  matching: find.bySubtype<ButtonStyleButton>(),
);

ButtonStyleButton button(WidgetTester tester, String name, String label) =>
    tester.widget<ButtonStyleButton>(inBlock(name, buttonNamed(label)));

Future<void> press(WidgetTester tester, String name, String label) async {
  await tester.tap(inBlock(name, buttonNamed(label)));
  await tester.pumpAndSettle();
}

/// Answers the open dialog with its button `label`.
Future<void> answer(WidgetTester tester, String label) async {
  await tester.tap(
    find.descendant(of: find.byType(AlertDialog), matching: buttonNamed(label)),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets("each home's block: its seeded memory with who wrote it, and "
      "Clear", (tester) async {
    await pumpSettings(tester);

    expect(inBlock("Cloud", find.text("What your agent remembers")), findsOne);
    expect(fieldText(tester, "Cloud"), cloudText);
    expect(
      inBlock(
        "Cloud",
        find.text(
          "Your agent keeps this text from one chat to the next. Every new "
          "chat on Cloud starts with this text.",
          findRichText: true,
        ),
      ),
      findsOne,
    );
    expect(
      inBlock(
        "Cloud",
        find.textContaining(RegExp(r"^Changed by your agent at .*[AP]M$")),
      ),
      findsOne,
    );
    expect(inBlock("Cloud", find.text(bottomLine)), findsOne);
    // Nothing to save until the text changes.
    expect(buttons(tester, "Cloud"), ["Clear"]);

    expect(
      inBlock("Work laptop", find.text("What your agent remembers")),
      findsOne,
    );
    expect(fieldText(tester, "Work laptop"), laptopText);
    expect(
      inBlock(
        "Work laptop",
        find.text(
          "Your agent keeps this text from one chat to the next. Every new "
          "chat on Work laptop starts with this text.",
          findRichText: true,
        ),
      ),
      findsOne,
    );
    expect(
      inBlock("Work laptop", find.textContaining("Changed by your agent at ")),
      findsOne,
    );
    expect(buttons(tester, "Work laptop"), ["Clear"]);
  });

  testWidgets("a memory never written shows the placeholder, no changed line, "
      "and no Clear", (tester) async {
    await pumpSettings(tester, scenario: "memory_empty", cloud: "");

    expect(fieldText(tester, "Cloud"), "");
    expect(
      tester
          .widget<TextField>(inBlock("Cloud", find.byType(TextField)))
          .decoration!
          .hintText,
      placeholder,
    );
    expect(inBlock("Cloud", find.textContaining("Changed by")), findsNothing);
    expect(buttons(tester, "Cloud"), isEmpty);
  });

  testWidgets("an edit shows Save and Cancel; Cancel puts the kept text "
      "back, and Save keeps it as the user's", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    final cloud = store.homes.value.firstWhere((h) => h.name == "Cloud").id;
    final mine = "$cloudText\nDrinks tea.";

    await type(tester, "Cloud", mine);
    expect(buttons(tester, "Cloud"), ["Save", "Cancel", "Clear"]);
    await press(tester, "Cloud", "Cancel");
    expect(fieldText(tester, "Cloud"), cloudText);
    expect(buttons(tester, "Cloud"), ["Clear"]);
    expect(sent.whereType<SetMemoryIntent>(), isEmpty);

    // Typing back to what is kept is no edit.
    await type(tester, "Cloud", "$cloudText!");
    await type(tester, "Cloud", cloudText);
    expect(buttons(tester, "Cloud"), ["Clear"]);

    await type(tester, "Cloud", mine);
    await press(tester, "Cloud", "Save");
    final saved = sent.whereType<SetMemoryIntent>().single;
    expect((saved.home, saved.text), (cloud, mine));
    await waitFor(tester, () => kept(store, "Cloud").text == mine);
    expect(buttons(tester, "Cloud"), ["Clear"]);
    expect(fieldText(tester, "Cloud"), mine);
    expect(
      inBlock("Cloud", find.textContaining(RegExp(r"^Changed by you at "))),
      findsOne,
    );
  });

  testWidgets("the count shows from 80% of the limit, in bytes, and past it "
      "Save is off and what was typed stays whole", (tester) async {
    final (store: _, :sent) = await pumpSettings(tester);
    Finder count(String line) => inBlock("Work laptop", find.text(line));

    await type(tester, "Work laptop", "a" * 6399);
    expect(
      inBlock("Work laptop", find.textContaining(" of 8,000")),
      findsNothing,
    );
    // "é" is two bytes.
    await type(tester, "Work laptop", "${"a" * 7410}é");
    expect(count("7,412 of 8,000"), findsOne);
    expect(button(tester, "Work laptop", "Save").onPressed, isNotNull);

    final long = "a" * 8123;
    await type(tester, "Work laptop", long);
    expect(count("8,123 of 8,000, 123 over"), findsOne);
    expect(button(tester, "Work laptop", "Save").onPressed, isNull);
    await tester.tap(
      inBlock("Work laptop", buttonNamed("Save")),
      warnIfMissed: false,
    );
    await tester.pump();
    expect(sent.whereType<SetMemoryIntent>(), isEmpty);
    expect(fieldText(tester, "Work laptop"), long);
    expect(buttons(tester, "Work laptop"), ["Save", "Cancel", "Clear"]);
  });

  testWidgets("Clear asks first, with the home's name, and then empties it", (
    tester,
  ) async {
    final (:store, :sent) = await pumpSettings(tester);
    final cloud = store.homes.value.firstWhere((h) => h.name == "Cloud").id;

    await press(tester, "Cloud", "Clear");
    final dialog = find.byType(AlertDialog);
    expect(
      find.descendant(
        of: dialog,
        matching: find.text("Clear what your agent remembers on Cloud?"),
      ),
      findsOne,
    );
    expect(
      find.descendant(
        of: dialog,
        matching: find.text("New chats on Cloud start without the memory."),
      ),
      findsOne,
    );
    await answer(tester, "Cancel");
    expect(sent.whereType<SetMemoryIntent>(), isEmpty);
    expect(fieldText(tester, "Cloud"), cloudText);

    await press(tester, "Cloud", "Clear");
    await answer(tester, "Clear");
    final cleared = sent.whereType<SetMemoryIntent>().single;
    expect((cleared.home, cleared.text), (cloud, ""));
    await waitFor(tester, () => kept(store, "Cloud").text.isEmpty);
    expect(fieldText(tester, "Cloud"), "");
    expect(buttons(tester, "Cloud"), isEmpty);
  });

  testWidgets("Clear says the earlier versions are erased only while "
      "lexe.bot erases a memory's entries", (tester) async {
    tester.view.physicalSize =
        const Size(800, 3600) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    final cloud = homes.first;
    t.apply(
      HomesUpdate(
        homes: [
          HomeView(
            id: cloud.id,
            kind: cloud.kind,
            name: cloud.name,
            selected: cloud.selected,
            connections: cloud.connections,
            connectors: cloud.connectors,
            connect: cloud.connect,
            newChat: cloud.newChat,
            files: cloud.files,
            memory: const MemoryView(
              text: cloudText,
              entries: [],
              len: 61,
              maxLen: 8000,
            ),
            secrets: cloud.secrets,
            state: cloud.state,
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: t.store, onChat: (_) {}),
        ),
      ),
    );
    await tester.pumpAndSettle();

    const plain = "New chats on Cloud start without the memory.";
    const erased =
        "New chats on Cloud start without the memory. The memory's earlier "
        "versions are erased from your devices and our servers. Clearing can't "
        "be undone. Chats you already have keep what they started with.";
    for (final (erases, entries, body) in [
      (false, false, plain),
      (true, false, plain),
      (true, true, erased),
    ]) {
      t.apply(erasing(erases, entries: entries));
      await tester.pumpAndSettle();
      await press(tester, "Cloud", "Clear");
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text(body),
        ),
        findsOne,
      );
      await answer(tester, "Cancel");
    }
    expect(t.dispatched.whereType<SetMemoryIntent>(), isEmpty);
  });

  testWidgets("the user's edits stay as the agent changes the memory, with a "
      "line that offers the new text after asking; saved, the user's text "
      "wins", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester);
    const notice = "Your agent changed the memory while you were editing.";
    final mine = "$cloudText\nDrinks tea.";
    await type(tester, "Cloud", mine);

    // The fake's agent keeps a message with "remember" in it.
    store.dispatch(const SendIntent(text: "Remember I swim"));
    await waitFor(tester, () => kept(store, "Cloud").text.contains("I swim"));
    expect(inBlock("Cloud", find.text(notice)), findsOne);
    expect(fieldText(tester, "Cloud"), mine);

    // Showing the agent's text asks first; kept edits stay.
    await press(tester, "Cloud", "Show the new text");
    expect(find.text("Drop your edits?"), findsOne);
    await answer(tester, "Cancel");
    expect(fieldText(tester, "Cloud"), mine);
    await press(tester, "Cloud", "Show the new text");
    await answer(tester, "Drop edits");
    expect(fieldText(tester, "Cloud"), kept(store, "Cloud").text);
    expect(inBlock("Cloud", find.text(notice)), findsNothing);

    // Saved over the agent's, the user's text wins.
    await type(tester, "Cloud", mine);
    store.dispatch(const SendIntent(text: "Remember I run"));
    await waitFor(tester, () => kept(store, "Cloud").text.contains("I run"));
    expect(inBlock("Cloud", find.text(notice)), findsOne);
    await press(tester, "Cloud", "Save");
    await waitFor(tester, () => kept(store, "Cloud").text == mine);
    expect(inBlock("Cloud", find.text(notice)), findsNothing);
    expect(fieldText(tester, "Cloud"), mine);
  });

  testWidgets("the switch, on by default, turns memory off and on; off, each "
      "block says so and stays editable", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    const off = "Memory is off.";
    final row = find.ancestor(
      of: find.text("Remember across chats"),
      matching: find.byType(SwitchListTile),
    );
    expect(
      find.descendant(
        of: row,
        matching: find.text(
          "When this setting is off, new chats start without the memory, and "
          "your agent adds nothing to the memory. The memory stays until you "
          "clear it.",
        ),
      ),
      findsOne,
    );
    expect(tester.widget<SwitchListTile>(row).value, isTrue);
    expect(find.textContaining(off, findRichText: true), findsNothing);

    await tester.ensureVisible(row);
    await tester.tap(row);
    await tester.pump();
    expect(sent.whereType<SetSettingsIntent>().last.memory, isFalse);
    await waitForSettings(tester, store, (settings) => !settings.memory);
    expect(tester.widget<SwitchListTile>(row).value, isFalse);
    for (final name in ["Cloud", "Work laptop"]) {
      expect(
        inBlock(name, find.textContaining(off, findRichText: true)),
        findsOne,
      );
    }
    await type(tester, "Cloud", "Edited while off");
    expect(buttons(tester, "Cloud"), ["Save", "Cancel", "Clear"]);

    await tester.tap(row);
    await tester.pump();
    expect(sent.whereType<SetSettingsIntent>().last.memory, isTrue);
    await waitForSettings(tester, store, (settings) => settings.memory);
    expect(find.textContaining(off, findRichText: true), findsNothing);
  });

  testWidgets("opened at a home's memory, Settings shows its block", (
    tester,
  ) async {
    await pumpSettings(
      tester,
      openAt: "Work laptop",
      size: const Size(390, 844),
    );
    final rect = tester.getRect(block("Work laptop"));
    expect(rect.top, lessThan(844));
    expect(rect.bottom, greaterThan(0));
    expect(
      inBlock("Work laptop", find.byType(TextField)).hitTestable(),
      findsOne,
    );
  });

  test("the words: the count from 80%, in bytes, and who changed it", () {
    expect(memoryCount("a" * 79, 100), isNull);
    expect(memoryCount("a" * 80, 100), (line: "80 of 100", over: false));
    expect(memoryCount("🫖" * 2000, 8000), (
      line: "8,000 of 8,000",
      over: false,
    ));
    expect(memoryCount("a" * 9234, 8000), (
      line: "9,234 of 8,000, 1,234 over",
      over: true,
    ));
    final now = DateTime(2026, 11, 26, 15);
    final morning = DateTime(2026, 11, 26, 9, 14).millisecondsSinceEpoch;
    final before = DateTime(2026, 11, 12, 9, 14).millisecondsSinceEpoch;
    expect(
      changedLine(
        ChangeView(by: ChangeAuthor.agent, at: morning),
        now: now,
      ),
      matches(RegExp(r"^Changed by your agent at 9:14\sAM$")),
    );
    expect(
      changedLine(
        ChangeView(by: ChangeAuthor.user, at: before),
        now: now,
      ),
      matches(RegExp(r"^Changed by you at Nov 12, 9:14\sAM$")),
    );
    expect(changedLine(null), isNull);
  });
}
