// Files inside another page: the place it starts at and tells of, what it
// leaves to the page around it, its controls in a narrow room, and the
// file it closes as another takes its place.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CloseFileIntent,
        FileEntryView,
        FileKind,
        FolderView,
        HomeFilesView,
        HomesUpdate,
        Intent,
        ListFilesIntent,
        ListTrashIntent,
        ListedFolderState,
        ListedTrashState,
        ReadFileIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/files.dart' show FilesPlace;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/file_edit.dart' show FileText;

import 'fixtures.dart';

const FilesPlace _notes = (
  home: "cloud",
  folder: "notes",
  file: null,
  trash: false,
);

const FilesPlace _file = (
  home: "cloud",
  folder: "notes",
  file: "notes/a.txt",
  trash: false,
);

FileEntryView _entry(String name, FileKind kind, {bool hidden = false}) =>
    FileEntryView(
      name: name,
      kind: kind,
      size: kind == FileKind.file ? 3 : null,
      hidden: hidden,
      kept: false,
    );

/// A store whose cloud home lists "notes", with the file [textFile] open if
/// `open`.
TestStore _listed({bool open = false}) {
  final t = TestStore()..signIn();
  _show(t, open: open);
  return t;
}

void _show(TestStore t, {bool open = false}) => t.apply(
  HomesUpdate(
    homes: [
      cloudWith(
        HomeFilesView(
          changesFiles: true,
          hasTrash: true,
          folder: FolderView(
            path: "notes",
            state: ListedFolderState(
              entries: [
                _entry("old", FileKind.dir),
                _entry("a.txt", FileKind.file),
                _entry(".secret", FileKind.file, hidden: true),
              ],
              more: false,
              readOnly: false,
            ),
            trashes: true,
          ),
          trash: const ListedTrashState(entries: []),
          file: open ? textFile("one") : null,
        ),
      ),
      homes.last,
    ],
  ),
);

/// Lets what was asked for show: a file that loads turns its circle for good.
Future<void> _pass(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

/// Shows Files at `place`, `width` wide in a window of 1280, beside a box to
/// type in. Gives each place it told of.
Future<List<FilesPlace>> _pump(
  WidgetTester tester,
  TestStore t,
  FilesPlace place, {
  double width = 600,
  Key? key,
  List<FilesPlace>? places,
}) async {
  tester.view.physicalSize = const Size(1280, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final told = places ?? [];
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Row(
          children: [
            const Expanded(child: TextField(key: ValueKey("message"))),
            SizedBox(
              width: width,
              child: FilesPage.inside(
                key: key,
                store: t.store,
                place: place,
                onPlace: told.add,
              ),
            ),
          ],
        ),
      ),
    ),
  );
  await _pass(tester);
  return told;
}

void main() {
  testWidgets("begins at its place, and tells of each move from it", (
    tester,
  ) async {
    final t = _listed();
    final told = await _pump(tester, t, _notes);
    expect(
      t.dispatched,
      contains(const ListFilesIntent(home: "cloud", path: "notes")),
    );
    expect(told, isEmpty);

    await tester.tap(find.text("a.txt"));
    await _pass(tester);
    expect(told.removeLast(), _file);

    _show(t, open: true);
    await _pass(tester);
    await tester.tap(find.text("Back to notes"));
    await _pass(tester);
    expect(told.removeLast(), _notes);

    await tester.tap(find.text("Trash"));
    await _pass(tester);
    expect(told.removeLast(), (
      home: "cloud",
      folder: "notes",
      file: null,
      trash: true,
    ));
    await tester.tap(find.text("Back to notes"));
    await _pass(tester);
    expect(told.removeLast(), _notes);

    await tester.tap(find.text("old"));
    await _pass(tester);
    expect(told.removeLast().folder, "notes/old");
    expect(told, isEmpty);
  });

  testWidgets("begins at the Trash, and tells of nothing yet", (tester) async {
    final t = _listed();
    final told = await _pump(tester, t, (
      home: "cloud",
      folder: "notes",
      file: null,
      trash: true,
    ));
    expect(find.text("The Trash is empty."), findsOneWidget);
    expect(t.dispatched, contains(const ListTrashIntent(home: "cloud")));
    expect(told, isEmpty);
  });

  testWidgets("has no way out and no choice of home", (tester) async {
    await _pump(tester, _listed(), _notes);
    expect(find.text("Files"), findsOneWidget);
    expect(find.byTooltip("Close"), findsNothing);
    expect(find.byType(DropdownButton), findsNothing);
    expect(find.text("Cloud"), findsOneWidget, reason: "the trail's alone");
  });

  testWidgets("labels its controls by its own room, not the window's", (
    tester,
  ) async {
    final t = _listed();
    await _pump(tester, t, _notes);
    expect(find.text("Show hidden (1)"), findsOneWidget);
    expect(find.byTooltip("More"), findsNothing);

    await _pump(tester, t, _notes, width: 400);
    expect(find.text("Show hidden (1)"), findsNothing);
    expect(find.byTooltip("More"), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets("closes its file before another in its place opens one", (
    tester,
  ) async {
    final t = _listed(open: true);
    await _pump(tester, t, _file, key: const ValueKey(1));
    t.dispatched.clear();

    const other = (
      home: "cloud",
      folder: "notes",
      file: "notes/b.txt",
      trash: false,
    );
    await _pump(tester, t, other, key: const ValueKey(2));
    expect(t.dispatched, const <Intent>[
      CloseFileIntent(home: "cloud"),
      ListFilesIntent(home: "cloud", path: "notes"),
      ReadFileIntent(home: "cloud", path: "notes/b.txt"),
    ]);
  });

  testWidgets("leaves the focus where its user types, outside it, as an edit "
      "of it ends", (tester) async {
    final t = _listed(open: true);
    await _pump(tester, t, _file);
    _show(t, open: true);
    await _pass(tester);
    await tester.tap(find.text("Edit"));
    await _pass(tester);
    await tester.enterText(find.byType(FileText), "two");
    await _pass(tester);
    expect(editsOf(t.store).atStake, isTrue);

    final message = find.byKey(const ValueKey("message"));
    await tester.tap(message);
    await _pass(tester);
    final box = tester.state<EditableTextState>(
      find.descendant(of: message, matching: find.byType(EditableText)),
    );
    expect(box.widget.focusNode.hasFocus, isTrue);

    // Its question, answered, gives the focus back to where it was.
    final asked = editsOf(t.store).mayLeave();
    await _pass(tester);
    await tester.tap(find.text("Discard"));
    await _pass(tester);
    expect(await asked, isTrue);
    expect(box.widget.focusNode.hasFocus, isTrue);
  });
}
