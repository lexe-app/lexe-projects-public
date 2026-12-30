// What each home's agent remembers, in Settings over the fake: a card for
// each memory with its days, which the user edits in place, adds or deletes;
// a save that is refused, which keeps the user's text; a memory that changes
// under an edit; where the text, the days and the buttons stand at rest and
// in editing, and where a finger presses; Clear, the switch off and on, and
// Settings opened at a home's block.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddMemoryEntryIntent,
        ChangeAuthor,
        ChangeMemoryEntryIntent,
        ChangeView,
        ErrorView,
        HomeView,
        HomesUpdate,
        Intent,
        MemoryEntryView,
        MemoryView,
        Pays,
        RemoveMemoryEntryIntent,
        SetMemoryIntent,
        SetSettingsIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/memory.dart' show changedLine, count, daysOf;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'fake.dart';
import 'fixtures.dart' show TestStore, erasing, homes;

/// The fake's seeded memories of "Cloud", as its block lists them.
const String lisbon = "Visits Lisbon for three days in March.";
const String food = "Likes food and walking.";

/// Its memories of "Work laptop", with which this device isn't paired.
const String reports =
    "Weekly reports go to team@example.com, as bullet points.";
const String report = "The weekly report starts from notes.md.";

const String emptyLine =
    "Nothing yet. Your agent adds memories as it learns what matters, and you "
    "can add one yourself.";

const String bottomLine =
    "A chat keeps the memory it started with, so changes show only in new "
    "chats.";

/// What a card says once its memory changed under the user's edit.
const String changedUnder = "This memory changed while you were editing.";

/// A day with its year, as a days line has it in `en_US`.
const String day = r"[A-Z][a-z]{2}\s\d{1,2},\s\d{4}";

const Size phone = Size(390, 844);
const Size wide = Size(1280, 800);

/// Loads the app's font: the test font's letters are each a square, wider
/// than the app's, and wrap elsewhere.
Future<void> loadFont() {
  final inter = FontLoader(Fonts.inter)
    ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
  return inter.load();
}

void resize(WidgetTester tester, Size size) {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// Shows Settings over `store`, opened at the memory of the home named
/// `openAt` if given: in a window as wide as [wide], as the dialog of two
/// panes, and else as a page.
Future<void> show(
  WidgetTester tester,
  ClientStore store, {
  String? openAt,
}) async {
  final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(
          store: store,
          onChat: (_) {},
          inDialog: width >= wide.width,
          memoryOf: openAt == null ? null : homeNamed(store, openAt).id,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

typedef Fake = ({ClientStore store, List<Intent> sent, List<ErrorView> errors});

/// Settings over the fake in `scenario`, `size` big (tall enough by default
/// to show each home's first cards), once each home's memory is read, "Cloud"
/// having `cloud` memories. Each intent sent is recorded in `sent`, and each
/// error in `errors`.
Future<Fake> pumpSettings(
  WidgetTester tester, {
  String scenario = "signed_in",
  int cloud = 2,
  String? openAt,
  Size size = const Size(800, 3600),
}) async {
  resize(tester, size);
  final sent = <Intent>[];
  final errors = <ErrorView>[];
  final store = (await tester.runAsync(() async {
    await loadFont();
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
    store.errors.listen(errors.add);
    await until(
      () =>
          store.settings.value != null &&
          store.homes.value.length == 2 &&
          kept(store, "Cloud").entries.length == cloud &&
          kept(store, "Work laptop").entries.length == 2,
    );
    return store;
  }))!;
  await show(tester, store, openAt: openAt);
  return (store: store, sent: sent, errors: errors);
}

/// Settings over a store of the test's own, whose one home "Cloud" remembers
/// `entries`.
Future<TestStore> pumpStill(
  WidgetTester tester,
  List<MemoryEntryView> entries, {
  Size size = const Size(800, 3600),
}) async {
  resize(tester, size);
  await tester.runAsync(loadFont);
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
          memory: MemoryView(text: "", entries: entries, len: 61, maxLen: 8000),
          secrets: cloud.secrets,
          state: cloud.state,
        ),
      ],
    ),
  );
  await show(tester, t.store, openAt: "Cloud");
  return t;
}

HomeView homeNamed(ClientStore store, String name) =>
    store.homes.value.firstWhere((home) => home.name == name);

/// What the home named `name` remembers, as the store has it.
MemoryView kept(ClientStore store, String name) =>
    homeNamed(store, name).memory;

/// The text of memory `id` of "Cloud", if it still has it.
String? textOf(ClientStore store, String id) => kept(
  store,
  "Cloud",
).entries.where((entry) => entry.id == id).firstOrNull?.text;

/// The block of the home named `name`.
Finder block(String name) => find.byWidgetPredicate(
  (widget) => widget is HomeMemory && widget.home.name == name,
);

Finder inside(Finder within, Finder finder) =>
    find.descendant(of: within, matching: finder);

/// The card of memory `id`, wherever it moves in the list.
Finder card(String id) => find.byKey(ValueKey(id));

/// The card of a new memory.
final Finder newCard = find.byKey(const ValueKey(#adding));

/// The cards' text fields in `within`.
Finder fields(Finder within) => inside(within, find.byType(TextField));

TextField field(WidgetTester tester, Finder card) =>
    tester.widget<TextField>(fields(card));

String fieldText(WidgetTester tester, Finder card) =>
    field(tester, card).controller!.text;

bool isEditing(WidgetTester tester, Finder card) =>
    !field(tester, card).readOnly;

/// The texts of the cards of the home named `name`, in order.
List<String> texts(WidgetTester tester, String name) => [
  for (final field in tester.widgetList<TextField>(fields(block(name))))
    field.controller!.text,
];

/// The line of days in `within`, or each of several.
Finder days(Finder within) =>
    inside(within, find.textContaining(RegExp("^(Added|Last came up) ")));

/// The lines of days of the home named `name`, in order.
List<String> daysLines(WidgetTester tester, String name) => [
  for (final line in tester.widgetList<Text>(days(block(name))))
    line.textSpan!.toPlainText(),
];

/// The labels of the buttons in `within`.
List<String> buttons(WidgetTester tester, Finder within) => [
  for (final button in tester.widgetList<ButtonStyleButton>(
    inside(within, find.bySubtype<ButtonStyleButton>()),
  ))
    (button.child! as Text).data!,
];

/// The button labelled `label` in `within`, of whatever kind.
Finder buttonNamed(Finder within, String label) => inside(
  within,
  find.ancestor(
    of: find.text(label),
    matching: find.bySubtype<ButtonStyleButton>(),
  ),
);

ButtonStyleButton button(WidgetTester tester, Finder within, String label) =>
    tester.widget<ButtonStyleButton>(buttonNamed(within, label));

bool hasFocus(WidgetTester tester, Finder within, String label) =>
    button(tester, within, label).focusNode!.hasPrimaryFocus;

Future<void> press(WidgetTester tester, Finder within, String label) async {
  final button = buttonNamed(within, label);
  await tester.ensureVisible(button);
  await tester.pumpAndSettle();
  await tester.tap(button);
  await tester.pumpAndSettle();
}

/// Types `text` in the field of `card`, in place of what it held.
Future<void> type(WidgetTester tester, Finder card, String text) async {
  await tester.enterText(fields(card), text);
  await tester.pumpAndSettle();
}

final Finder dialog = find.byType(AlertDialog);

/// Answers the open dialog with its button `label`.
Future<void> answer(WidgetTester tester, String label) async {
  await tester.tap(buttonNamed(dialog, label));
  await tester.pumpAndSettle();
}

/// The box that `card` draws.
Rect boxOf(WidgetTester tester, Finder card) =>
    tester.getRect(inside(card, find.byType(DecoratedBox)).first);

/// The box around the buttons of `card`.
Rect rowOf(WidgetTester tester, Finder card) => [
  for (final label in buttons(tester, card))
    tester.getRect(buttonNamed(card, label)),
].reduce((a, b) => a.expandToInclude(b));

typedef Places = ({
  String size,
  String field,
  String lines,
  String? days,
  String row,
});

/// Where all of `card` stands, from its own corner: its size, its field, the
/// boxes of its field's lines, its days if it has any, and its buttons' row,
/// whose left edge is its words'. Each to a tenth of a pixel, as a page that
/// scrolls adds noise far under it.
Places places(WidgetTester tester, Finder card) {
  final box = boxOf(tester, card);
  final from = -box.topLeft;
  final text = tester
      .state<EditableTextState>(inside(card, find.byType(EditableText)))
      .renderEditable;
  final row = rowOf(tester, card).shift(from);
  final line = days(card);
  return (
    size: "${box.size}",
    field: "${tester.getRect(fields(card)).shift(from)}",
    lines: text
        .getBoxesForSelection(
          TextSelection(
            baseOffset: 0,
            extentOffset: fieldText(tester, card).length,
          ),
        )
        .join("\n"),
    days: line.evaluate().isEmpty
        ? null
        : "${tester.getRect(line).shift(from)}",
    row: "${row.topRight} ${row.bottomRight}",
  );
}

void main() {
  setUpAll(date_format.initializeDateLocaleData);

  testWidgets("each home's block: a card for each memory with its days, and "
      "who changed them", (tester) async {
    await pumpSettings(tester);

    expect(texts(tester, "Cloud"), [lisbon, food]);
    expect(daysLines(tester, "Cloud"), [
      matches(RegExp("^Added $day · Last came up $day\$")),
      matches(RegExp("^Added $day\$")),
    ]);
    expect(texts(tester, "Work laptop"), [reports, report]);
    expect(daysLines(tester, "Work laptop"), [
      matches(RegExp("^Added $day\$")),
      matches(RegExp("^Added $day\$")),
    ]);
    for (final name in ["Cloud", "Work laptop"]) {
      final home = block(name);
      for (final line in [
        find.text("What your agent remembers"),
        find.text(
          "Your agent keeps these memories from one chat to the next. Every "
          "new chat on $name starts with them.",
          findRichText: true,
        ),
        find.textContaining(RegExp(r"^Changed by your agent at .*[AP]M$")),
        find.text(bottomLine),
      ]) {
        expect(inside(home, line), findsOne);
      }
      expect(buttons(tester, home), [
        "Add a memory",
        "Edit",
        "Delete",
        "Edit",
        "Delete",
        "Clear",
      ]);
    }
  });

  testWidgets("memories without dates have no line of days", (tester) async {
    await pumpSettings(tester, scenario: "memory_undated", cloud: 5);
    expect(texts(tester, "Cloud"), hasLength(5));
    expect(daysLines(tester, "Cloud"), isEmpty);
  });

  testWidgets("an empty memory says so, with no Clear, until a new memory's "
      "card opens", (tester) async {
    await pumpSettings(tester, scenario: "memory_empty", cloud: 0);
    final cloud = block("Cloud");
    expect(inside(cloud, find.text(emptyLine)), findsOne);
    expect(inside(cloud, find.textContaining("Changed by")), findsNothing);
    expect(buttons(tester, cloud), ["Add a memory"]);

    await press(tester, cloud, "Add a memory");
    expect(inside(cloud, find.text(emptyLine)), findsNothing);
    expect(newCard, findsOne);
  });

  testWidgets("a tap on a card's text does nothing; Edit focuses its field, "
      "the caret at the end; Cancel puts the text back", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final first = card(kept(store, "Cloud").entries.first.id);
    TextSelection selection() => field(tester, first).controller!.selection;
    const atEnd = TextSelection.collapsed(offset: lisbon.length);
    expect(find.bySemanticsLabel(lisbon), findsOne);

    await tester.tapAt(tester.getCenter(fields(first)));
    await tester.pumpAndSettle();
    expect(isEditing(tester, first), isFalse);
    expect(field(tester, first).focusNode!.hasFocus, isFalse);
    expect(buttons(tester, first), ["Edit", "Delete"]);

    await press(tester, first, "Edit");
    expect(isEditing(tester, first), isTrue);
    expect(field(tester, first).focusNode!.hasPrimaryFocus, isTrue);
    expect(selection(), atEnd);
    expect(tester.getSemantics(fields(first)).label, "Memory");
    expect(buttons(tester, first), ["Save", "Cancel"]);

    // A caret the user moved, in an edit cancelled with the text as it was,
    // goes back to the end with the next "Edit".
    await tester.tapAt(tester.getTopLeft(fields(first)) + const Offset(1, 4));
    await tester.pumpAndSettle();
    expect((selection().isCollapsed, selection().extentOffset), (true, 0));
    await press(tester, first, "Cancel");
    await press(tester, first, "Edit");
    expect(selection(), atEnd);

    await type(tester, first, "Visits Porto.");
    await press(tester, first, "Cancel");
    expect(isEditing(tester, first), isFalse);
    expect(fieldText(tester, first), lisbon);
    expect(hasFocus(tester, first, "Edit"), isTrue);
    expect(sent.whereType<ChangeMemoryEntryIntent>(), isEmpty);
  });

  testWidgets("Save sends the trimmed text, and the card leaves editing once "
      "the memory shows it, first in the list", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final id = kept(store, "Cloud").entries.last.id;
    final edited = card(id);
    const text = "Likes food, walking and tea.";

    await press(tester, edited, "Edit");
    await type(tester, edited, "  $text\n");
    await press(tester, edited, "Save");
    expect(sent.whereType<ChangeMemoryEntryIntent>(), [
      ChangeMemoryEntryIntent(
        home: homeNamed(store, "Cloud").id,
        id: id,
        text: text,
      ),
    ]);

    await waitFor(tester, () => textOf(store, id) == text);
    expect(isEditing(tester, edited), isFalse);
    expect(texts(tester, "Cloud"), [text, lisbon]);
    expect(hasFocus(tester, edited, "Edit"), isTrue);
    expect(
      inside(block("Cloud"), find.textContaining("Changed by you at ")),
      findsOne,
    );
  });

  testWidgets("Save is off for a blank text, and sends nothing for the same "
      "one", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final first = card(kept(store, "Cloud").entries.first.id);
    await press(tester, first, "Edit");
    await type(tester, first, " \n ");
    expect(button(tester, first, "Save").onPressed, isNull);

    await type(tester, first, "$lisbon\n");
    expect(button(tester, first, "Save").onPressed, isNotNull);
    await press(tester, first, "Save");
    expect(isEditing(tester, first), isFalse);
    expect(fieldText(tester, first), lisbon);
    expect(sent.whereType<ChangeMemoryEntryIntent>(), isEmpty);
  });

  testWidgets("Add a memory opens an empty card over the list, which goes "
      "once the memory has the new one", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final cloud = block("Cloud");

    await press(tester, cloud, "Add a memory");
    expect(texts(tester, "Cloud"), ["", lisbon, food]);
    expect(field(tester, newCard).focusNode!.hasPrimaryFocus, isTrue);
    expect(tester.getSemantics(fields(newCard)).label, "New memory");
    expect(buttons(tester, newCard), ["Save", "Cancel"]);
    expect(button(tester, newCard, "Save").onPressed, isNull);
    expect(button(tester, cloud, "Add a memory").onPressed, isNull);
    await press(tester, newCard, "Cancel");
    expect(newCard, findsNothing);
    expect(hasFocus(tester, cloud, "Add a memory"), isTrue);

    // One that says what another says is a memory of its own.
    await press(tester, cloud, "Add a memory");
    await type(tester, newCard, " $food");
    await press(tester, newCard, "Save");
    expect(sent.whereType<AddMemoryEntryIntent>(), [
      AddMemoryEntryIntent(home: homeNamed(store, "Cloud").id, text: food),
    ]);
    await waitFor(tester, () => kept(store, "Cloud").entries.length == 3);
    expect(newCard, findsNothing);
    expect(texts(tester, "Cloud"), [food, lisbon, food]);
    expect(button(tester, cloud, "Add a memory").onPressed, isNotNull);
    expect(hasFocus(tester, cloud, "Add a memory"), isTrue);
  });

  testWidgets("a new memory that the full memory refuses keeps its card and "
      "text, though another says the same", (tester) async {
    final (:store, :sent, :errors) = await pumpSettings(
      tester,
      scenario: "memory_full",
      cloud: 64,
    );
    final cloud = block("Cloud");
    expect(inside(cloud, find.text("8,000 of 8,000")), findsOne);
    final entries = kept(store, "Cloud").entries;
    final text = entries[1].text;

    await press(tester, cloud, "Add a memory");
    await type(tester, newCard, text);
    await press(tester, newCard, "Save");
    expect(sent.whereType<AddMemoryEntryIntent>(), hasLength(1));
    await waitFor(tester, () => errors.isNotEmpty);
    expect(
      errors.single.message,
      startsWith("Memory holds at most 8,000 bytes, and with this"),
    );

    // The card looks at the memory again as it changes.
    store.dispatch(
      RemoveMemoryEntryIntent(
        home: homeNamed(store, "Cloud").id,
        id: entries.last.id,
      ),
    );
    await waitFor(tester, () => kept(store, "Cloud").entries.length == 63);
    expect(fieldText(tester, newCard), text);
    expect(buttons(tester, newCard), ["Save", "Cancel"]);
    expect(button(tester, newCard, "Save").onPressed, isNotNull);
  });

  testWidgets("what is typed after a refusal stays as the memory comes to "
      "the refused text", (tester) async {
    final (:store, :sent, :errors) = await pumpSettings(
      tester,
      scenario: "memory_full",
      cloud: 64,
    );
    final home = homeNamed(store, "Cloud").id;
    final [entry, other, ...] = kept(store, "Cloud").entries;
    final edited = card(entry.id);
    final refused = "${entry.text} So it is.";
    final typed = "${entry.text} So it was.";

    await press(tester, edited, "Edit");
    await type(tester, edited, refused);
    await press(tester, edited, "Save");
    expect(sent.whereType<ChangeMemoryEntryIntent>(), hasLength(1));
    await waitFor(tester, () => errors.isNotEmpty);
    expect(isEditing(tester, edited), isTrue);
    expect(fieldText(tester, edited), refused);
    await type(tester, edited, typed);

    // Another writer makes room, and gives the memory the refused text.
    store
      ..dispatch(RemoveMemoryEntryIntent(home: home, id: other.id))
      ..dispatch(
        ChangeMemoryEntryIntent(home: home, id: entry.id, text: refused),
      );
    await waitFor(tester, () => textOf(store, entry.id) == refused);
    expect(isEditing(tester, edited), isTrue);
    expect(fieldText(tester, edited), typed);
    expect(inside(edited, find.text(changedUnder)), findsOne);
  });

  testWidgets("an edit stays as its memory changes, with a line that offers "
      "the new text after asking; saved, the user's text wins", (tester) async {
    final (:store, sent: _, errors: _) = await pumpSettings(tester);
    final home = homeNamed(store, "Cloud").id;
    final [other, entry] = kept(store, "Cloud").entries;
    final edited = card(entry.id);
    final notice = inside(edited, find.text(changedUnder));
    const mine = "$food Drinks tea.";
    Future<void> change(String id, String text) async {
      store.dispatch(ChangeMemoryEntryIntent(home: home, id: id, text: text));
      await waitFor(tester, () => textOf(store, id) == text);
    }

    await press(tester, edited, "Edit");
    await type(tester, edited, mine);
    // Another memory's change is none of this card's.
    await change(other.id, "Visits Porto.");
    expect(notice, findsNothing);

    await change(entry.id, "Likes swimming.");
    expect(notice, findsOne);
    expect(fieldText(tester, edited), mine);
    expect(field(tester, edited).focusNode!.hasPrimaryFocus, isTrue);
    expect(buttons(tester, edited), ["Show the new text", "Save", "Cancel"]);

    // Showing the new text asks first; kept edits stay.
    await press(tester, edited, "Show the new text");
    for (final words in [
      "Drop your edits?",
      "The card shows what your agent keeps now.",
    ]) {
      expect(inside(dialog, find.text(words)), findsOne);
    }
    await answer(tester, "Cancel");
    expect(isEditing(tester, edited), isTrue);
    expect(fieldText(tester, edited), mine);
    await press(tester, edited, "Show the new text");
    await answer(tester, "Drop edits");
    expect(isEditing(tester, edited), isFalse);
    expect(fieldText(tester, edited), "Likes swimming.");
    expect(notice, findsNothing);
    expect(hasFocus(tester, edited, "Edit"), isTrue);

    // Saved over the other's, the user's text wins.
    await press(tester, edited, "Edit");
    await type(tester, edited, mine);
    await change(entry.id, "Likes hiking.");
    expect(notice, findsOne);
    await press(tester, edited, "Save");
    await waitFor(tester, () => textOf(store, entry.id) == mine);
    expect(isEditing(tester, edited), isFalse);
    expect(fieldText(tester, edited), mine);
    expect(notice, findsNothing);
  });

  testWidgets("Delete asks first, with the home's name, and then deletes the "
      "one memory", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final id = kept(store, "Cloud").entries.first.id;

    await press(tester, card(id), "Delete");
    expect(inside(dialog, find.text("Delete this memory?")), findsOne);
    expect(
      inside(dialog, find.text("New chats on Cloud start without it.")),
      findsOne,
    );
    await answer(tester, "Cancel");
    expect(sent.whereType<RemoveMemoryEntryIntent>(), isEmpty);
    expect(texts(tester, "Cloud"), [lisbon, food]);

    await press(tester, card(id), "Delete");
    await answer(tester, "Delete");
    expect(sent.whereType<RemoveMemoryEntryIntent>(), [
      RemoveMemoryEntryIntent(home: homeNamed(store, "Cloud").id, id: id),
    ]);
    await waitFor(tester, () => kept(store, "Cloud").entries.length == 1);
    expect(texts(tester, "Cloud"), [food]);
  });

  testWidgets("Delete and Clear say what is erased only while lexe.bot "
      "erases a memory's entries", (tester) async {
    final t = await pumpStill(tester, const [
      MemoryEntryView(id: "food", text: food),
    ]);
    const deleting = "New chats on Cloud start without it.";
    const clearing = "New chats on Cloud start without the memory.";
    for (final (label, plain, erased) in [
      (
        "Delete",
        deleting,
        "$deleting The memory is erased from your devices and our servers. "
            "Deleting can't be undone. Chats you already have keep what they "
            "started with.",
      ),
      (
        "Clear",
        clearing,
        "$clearing The memory's earlier versions are erased from your "
            "devices and our servers. Clearing can't be undone. Chats you "
            "already have keep what they started with.",
      ),
    ]) {
      for (final (erases, entries, body) in [
        (false, false, plain),
        (true, false, plain),
        (true, true, erased),
      ]) {
        t.apply(erasing(erases, entries: entries));
        await tester.pumpAndSettle();
        await press(tester, block("Cloud"), label);
        expect(inside(dialog, find.text(body)), findsOne);
        await answer(tester, "Cancel");
      }
    }
    expect(t.dispatched.whereType<RemoveMemoryEntryIntent>(), isEmpty);
    expect(t.dispatched.whereType<SetMemoryIntent>(), isEmpty);
  });

  testWidgets("Clear asks first, with the home's name, and then empties it", (
    tester,
  ) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final cloud = block("Cloud");

    await press(tester, cloud, "Clear");
    for (final words in [
      "Clear what your agent remembers on Cloud?",
      "New chats on Cloud start without the memory.",
    ]) {
      expect(inside(dialog, find.text(words)), findsOne);
    }
    await answer(tester, "Cancel");
    expect(sent.whereType<SetMemoryIntent>(), isEmpty);
    expect(texts(tester, "Cloud"), [lisbon, food]);

    await press(tester, cloud, "Clear");
    await answer(tester, "Clear");
    expect(sent.whereType<SetMemoryIntent>(), [
      SetMemoryIntent(home: homeNamed(store, "Cloud").id, text: ""),
    ]);
    await waitFor(tester, () => kept(store, "Cloud").entries.isEmpty);
    expect(texts(tester, "Cloud"), isEmpty);
    expect(buttons(tester, cloud), ["Add a memory"]);
  });

  testWidgets("the switch, on by default, turns memory off and on; off, each "
      "block says so and its cards still work", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final off = find.textContaining("Memory is off.", findRichText: true);
    final row = find.ancestor(
      of: find.text("Remember across chats"),
      matching: find.byType(SwitchListTile),
    );
    expect(
      inside(
        row,
        find.text(
          "When this setting is off, new chats start without the memory, and "
          "your agent adds nothing to the memory. The memory stays until you "
          "clear it.",
        ),
      ),
      findsOne,
    );
    expect(tester.widget<SwitchListTile>(row).value, isTrue);
    expect(off, findsNothing);

    await tester.ensureVisible(row);
    await tester.tap(row);
    await tester.pump();
    expect(sent.whereType<SetSettingsIntent>().last.memory, isFalse);
    await waitForSettings(tester, store, (settings) => !settings.memory);
    expect(tester.widget<SwitchListTile>(row).value, isFalse);
    for (final name in ["Cloud", "Work laptop"]) {
      expect(inside(block(name), off), findsOne);
    }

    final id = kept(store, "Cloud").entries.first.id;
    await press(tester, card(id), "Edit");
    await type(tester, card(id), "Edited while off");
    await press(tester, card(id), "Save");
    await waitFor(tester, () => textOf(store, id) == "Edited while off");
    expect(isEditing(tester, card(id)), isFalse);

    await tester.ensureVisible(row);
    await tester.tap(row);
    await tester.pump();
    expect(sent.whereType<SetSettingsIntent>().last.memory, isTrue);
    await waitForSettings(tester, store, (settings) => settings.memory);
    expect(off, findsNothing);
  });

  testWidgets("an edit that an unpaired home refuses keeps its text", (
    tester,
  ) async {
    final (:store, :sent, :errors) = await pumpSettings(tester);
    final edited = card(kept(store, "Work laptop").entries.first.id);
    await press(tester, edited, "Edit");
    await type(tester, edited, "Reports are weekly.");
    await press(tester, edited, "Save");
    expect(sent.whereType<ChangeMemoryEntryIntent>(), hasLength(1));
    await waitFor(tester, () => errors.isNotEmpty);
    expect(errors.single.message, "Pair this device with Work laptop first.");
    expect(isEditing(tester, edited), isTrue);
    expect(fieldText(tester, edited), "Reports are weekly.");
    expect(kept(store, "Work laptop").entries.first.text, reports);
  });

  testWidgets("opened at a home's memory, Settings shows its block", (
    tester,
  ) async {
    await pumpSettings(tester, openAt: "Work laptop", size: phone);
    final rect = tester.getRect(block("Work laptop"));
    expect(rect.top, lessThan(phone.height));
    expect(rect.bottom, greaterThan(0));
    expect(
      inside(block("Work laptop"), find.text("Add a memory")).hitTestable(),
      findsOne,
    );
  });

  group("Edit moves nothing", () {
    for (final (where, size, platform) in [
      ("on an iPhone", phone, TargetPlatform.iOS),
      ("wide", wide, TargetPlatform.macOS),
    ]) {
      for (final (what, scenario, cloud, cards) in [
        ("a short and a long memory", "memory_undated", 5, [0, 2]),
        ("memories with days", "signed_in", 2, [0, 1]),
      ]) {
        testWidgets("$where, of $what", (tester) async {
          final (:store, sent: _, errors: _) = await pumpSettings(
            tester,
            scenario: scenario,
            cloud: cloud,
            openAt: "Cloud",
            size: size,
          );
          for (final i in cards) {
            final shown = card(kept(store, "Cloud").entries[i].id);
            // The card stands in the middle of the view.
            await Scrollable.ensureVisible(
              tester.element(shown),
              alignment: 0.5,
            );
            await tester.pumpAndSettle();
            final rest = places(tester, shown);
            final restInWindow = tester.getRect(fields(shown));

            await tester.tap(buttonNamed(shown, "Edit"));
            await tester.pumpAndSettle();
            expect(isEditing(tester, shown), isTrue);
            expect(places(tester, shown), rest);
            // Nor does the page scroll under the card.
            expect(tester.getRect(fields(shown)), restInWindow);
            await press(tester, shown, "Cancel");
          }
        }, variant: TargetPlatformVariant.only(platform));
      }
    }
  });

  testWidgets("on Android, Edit moves only the buttons, under the reach of the "
      "caret's handle, which else takes a tap on Save", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(
      tester,
      openAt: "Cloud",
      size: phone,
    );
    final edited = card(kept(store, "Cloud").entries.last.id);
    double under() =>
        rowOf(tester, edited).top - tester.getRect(fields(edited)).bottom;
    final rest = places(tester, edited);
    expect(under(), closeTo(4, 0.01));

    await press(tester, edited, "Edit");
    final editing = places(tester, edited);
    expect(
      (editing.field, editing.lines, editing.days),
      (rest.field, rest.lines, rest.days),
    );
    expect(under(), closeTo(32, 0.01));

    // A text that ends over "Save": the handle hangs there, hidden.
    final save = buttonNamed(edited, "Save");
    final text = tester
        .state<EditableTextState>(inside(edited, find.byType(EditableText)))
        .renderEditable;
    var typed = "";
    double caret() => text
        .localToGlobal(
          text
              .getLocalRectForCaret(TextPosition(offset: typed.length))
              .bottomCenter,
        )
        .dx;
    do {
      typed += "a";
      await type(tester, edited, typed);
    } while (caret() < tester.getCenter(save).dx - 4);
    await tester.tapAt(tester.getCenter(save));
    await tester.pumpAndSettle();
    expect(sent.whereType<ChangeMemoryEntryIntent>(), hasLength(1));
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  group("the buttons stand", () {
    final added = DateTime(2026, 12, 17, 12).millisecondsSinceEpoch;
    final cameUp = DateTime(2026, 12, 27, 12).millisecondsSinceEpoch;
    final both = MemoryEntryView(
      id: "food",
      text: food,
      recorded: added,
      lastCameUp: cameUp,
    );
    final one = MemoryEntryView(id: "food", text: food, recorded: added);
    // Days too long for a line part between the two, unless the buttons then
    // have no room beside the second.
    for (final (where, entry, width, lines, beside, parted) in [
      ("under two days on one line", both, 412.0, 1, false, false),
      ("beside one day", one, 390.0, 1, true, false),
      (
        "beside the second of two days, each on its line",
        both,
        390.0,
        2,
        true,
        true,
      ),
      (
        "beside the last words of two days, where a day's own line leaves "
            "them no room",
        both,
        360.0,
        2,
        true,
        false,
      ),
    ]) {
      testWidgets(
        "$where, at rest and in editing",
        (tester) async {
          await pumpStill(tester, [entry], size: Size(width, 844));
          final shown = card("food");
          void check() {
            final line = tester.getRect(days(shown));
            final row = rowOf(tester, shown);
            expect(
              tester.widget<Text>(days(shown)).textSpan!.toPlainText(),
              {true: contains("\n"), false: isNot(contains("\n"))}[parted],
            );
            // The last line of the days is as high as the buttons, and a
            // line over it closer.
            expect(line.height, closeTo(24 + 18.0 * (lines - 1), 0.01));
            expect(row.height, 24);
            if (beside) {
              expect(row.bottom, closeTo(line.bottom, 0.01));
            } else {
              expect(row.top, closeTo(line.bottom + 4, 0.01));
            }
            expect(boxOf(tester, shown).bottom, closeTo(row.bottom + 8, 0.01));
          }

          check();
          await press(tester, shown, "Edit");
          expect(isEditing(tester, shown), isTrue);
          check();
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  });

  testWidgets("a finger presses a button from the room around it, but not "
      "from the field in editing", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final first = card(kept(store, "Cloud").entries.first.id);
    Rect drawn(String label) => tester.getRect(buttonNamed(first, label));

    await tester.tapAt(drawn("Delete").bottomCenter + const Offset(0, 6));
    await tester.pumpAndSettle();
    expect(inside(dialog, find.text("Delete this memory?")), findsOne);
    await answer(tester, "Cancel");

    await tester.tapAt(drawn("Edit").topCenter - const Offset(0, 10));
    await tester.pumpAndSettle();
    expect(isEditing(tester, first), isTrue);

    await type(tester, first, "Visits Porto.");
    final last = tester.getRect(fields(first)).bottom - 2;
    await tester.tapAt(Offset(drawn("Save").center.dx, last));
    await tester.pumpAndSettle();
    expect(isEditing(tester, first), isTrue);
    expect(sent.whereType<ChangeMemoryEntryIntent>(), isEmpty);
  }, variant: TargetPlatformVariant.mobile());

  testWidgets("on Android, where Save and Cancel stand lower, a finger "
      "presses them from as far over them as Edit", (tester) async {
    final (:store, :sent, errors: _) = await pumpSettings(tester);
    final first = card(kept(store, "Cloud").entries.first.id);
    await press(tester, first, "Edit");
    await type(tester, first, "Visits Porto.");
    final save = tester.getRect(buttonNamed(first, "Save"));
    await tester.tapAt(save.topCenter - const Offset(0, 10));
    await tester.pumpAndSettle();
    expect(sent.whereType<ChangeMemoryEntryIntent>(), hasLength(1));
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets(
    "a pointer presses only the button itself",
    (tester) async {
      final (:store, sent: _, errors: _) = await pumpSettings(tester);
      final first = card(kept(store, "Cloud").entries.first.id);
      final edit = tester.getRect(buttonNamed(first, "Edit"));
      await tester.tapAt(edit.topCenter - const Offset(0, 10));
      await tester.pumpAndSettle();
      expect(isEditing(tester, first), isFalse);
      await tester.tapAt(edit.center);
      await tester.pumpAndSettle();
      expect(isEditing(tester, first), isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  test("a memory's days: both, one, one for the same day, or none", () {
    int at(int day, int hour) =>
        DateTime(2026, 12, day, hour).millisecondsSinceEpoch;
    List<String> of(int? recorded, int? lastCameUp) => [
      for (final day in daysOf(
        MemoryEntryView(
          id: "a",
          text: food,
          recorded: recorded,
          lastCameUp: lastCameUp,
        ),
        locale: "en_US",
      ))
        day.replaceAll("\u00a0", " "),
    ];
    expect(of(at(17, 9), at(27, 9)), [
      "Added Dec 17, 2026",
      "Last came up Dec 27, 2026",
    ]);
    expect(of(at(17, 9), null), ["Added Dec 17, 2026"]);
    expect(of(null, at(27, 9)), ["Last came up Dec 27, 2026"]);
    expect(of(at(17, 1), at(17, 23)), ["Added Dec 17, 2026"]);
    expect(of(null, null), isEmpty);
  });

  test("the words: the count from 80%, and who changed it", () {
    expect(count(79, 100), isNull);
    expect(count(80, 100), (line: "80 of 100", over: false));
    expect(count(8000, 8000), (line: "8,000 of 8,000", over: false));
    expect(count(9234, 8000), (line: "9,234 of 8,000, 1,234 over", over: true));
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
