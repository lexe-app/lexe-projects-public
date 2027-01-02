// The Files page's text editor: where Edit is offered, the text that becomes
// editable where it is, the head's two sets of buttons, the ways off an edit
// and their questions, a quit of the app over one, its keys and focus, and the
// bars under a text; on made-up views, and in the fake's scenes.

import 'dart:async' show unawaited;
import 'dart:typed_data' show ByteData;
import 'dart:ui' show AppExitResponse;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChangedFileSaveState,
        CloseFileIntent,
        ComputerView,
        CopyView,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        FailedFileSaveState,
        FailedFileState,
        FileEntryView,
        FileKind,
        FileSaveState,
        FileState,
        FileView,
        FolderView,
        HomeFilesView,
        HomeKind,
        HomeState,
        HomeView,
        HomesUpdate,
        ListedFolderState,
        MdBlock,
        NeedsCodePairingState,
        Newer,
        OnlineHomeState,
        ParagraphMdBlock,
        ReadFileIntent,
        SaveFileIntent,
        SavingFileSaveState,
        TextFileState,
        TextInline,
        UnpairedHomeState;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderEditable, RenderParagraph;
import 'package:flutter/services.dart'
    show LogicalKeyboardKey, MethodCall, MethodChannel, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/file_edit.dart' show editsOf, maxEdit;
import 'package:lexe_bot/quit.dart' show onQuitAsked;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/route/home.dart' show HomeShell;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/file_edit.dart' show FileText;

import 'drops.dart' show desktop;
import 'fake.dart';
import 'fixtures.dart';

const _path = "notes/a.txt";
const _other = "notes/b.txt";
const _why = "This computer doesn't let lexe.bot change this folder.";
const _saving = SavingFileSaveState(waking: false);
const _failed = FailedFileSaveState(why: _why);
const _online = OnlineHomeState(computer: ComputerView.ready);

const _phone = Size(390, 800);
const _window = Size(1280, 800);

/// Where Files shows: as a phone's page, or in a wide window's dialog.
const _layouts = [("as a page", _phone), ("in the dialog", _window)];

void main() {
  group("Edit", () {
    testWidgets("is offered for text that its home lets change, of at most "
        "64 KiB, by a name that shows as text", (tester) async {
      final t = await _open(tester, "one");
      expect(_button("Edit"), findsOneWidget);
      expect(_button("Download"), findsOneWidget);

      Future<void> offered(bool offered, {required String reason}) async {
        await tester.pump();
        expect(
          _button("Edit"),
          offered ? findsOneWidget : findsNothing,
          reason: reason,
        );
        expect(_button("Download"), findsOneWidget, reason: reason);
      }

      t.shows("one", editable: false);
      await offered(false, reason: "its home says no");
      // The text shows in the same field, so nothing moves as Edit comes.
      expect(find.byType(FileText), findsOneWidget);
      t.shows("one", version: null);
      await offered(false, reason: "no version");
      t.shows("one", size: maxEdit + 1);
      await offered(false, reason: "too long");
      expect(find.byType(FileText), findsNothing);
      t.shows("one", size: maxEdit);
      await offered(true, reason: "as long as may be");
    });

    testWidgets("isn't offered for an SVG or a PDF that reads as text", (
      tester,
    ) async {
      for (final name in ["a.svg", "a.pdf"]) {
        await _open(
          tester,
          '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>',
          path: "notes/$name",
        );
        expect(_button("Download"), findsOneWidget, reason: name);
        expect(_button("Edit"), findsNothing, reason: name);
        expect(find.byType(FileText), findsNothing, reason: name);
      }
    });

    testWidgets("puts the caret at the first line that shows whole under the "
        "head, and the focus in the text", (tester) async {
      await _open(tester, _long);
      await _edit(tester);
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);
      expect(_box(tester).selection, const TextSelection.collapsed(offset: 0));
      await _tap(tester, "Cancel");

      _scrolled(tester).jumpTo(1003);
      await tester.pump();
      await _edit(tester);
      final caret = _box(tester).selection.baseOffset;
      expect(_long[caret - 1], "\n");
      final height = _text(tester).preferredLineHeight;
      final top = _lineTop(tester, caret);
      final under = _headBottom(tester);
      expect(top, greaterThanOrEqualTo(under - 1));
      expect(top, lessThan(under + height));
      expect(_scrolled(tester).pixels, 1003);
    });

    testWidgets("keeps what is selected, and the page where it is", (
      tester,
    ) async {
      await _open(tester, _long);
      const selection = TextSelection(baseOffset: 3, extentOffset: 9);
      _box(tester).selection = selection;
      _scrolled(tester).jumpTo(2000);
      await tester.pump();
      await _edit(tester);
      expect(_box(tester).selection, selection);
      expect(_scrolled(tester).pixels, 2000);

      // Nor as the keyboard comes up, until something is typed.
      tester.view.viewInsets = const FakeViewPadding(bottom: 300);
      await tester.pumpAndSettle();
      expect(_scrolled(tester).pixels, 2000);
      await _type(tester, "x");
      await tester.pumpAndSettle();
      expect(_scrolled(tester).pixels, lessThan(200));
    });

    testWidgets("shows a rendered file's source in its place, and the end of "
        "the edit brings the page back where it was", (tester) async {
      final paragraphs = [for (var i = 0; i < 80; i++) "Paragraph $i."];
      final source = paragraphs.join("\n\n");
      final t = await _open(
        tester,
        source,
        path: "notes/a.md",
        markdown: [
          for (final text in paragraphs)
            ParagraphMdBlock(inlines: [TextInline(text: text)]),
        ],
      );
      expect(find.byType(FileText), findsNothing);
      _scrolled(tester).jumpTo(600);
      await tester.pump();
      await _edit(tester);
      expect(_box(tester).text, source);
      expect(find.byType(SelectionArea), findsNothing);

      _scrolled(tester).jumpTo(100);
      await _tap(tester, "Cancel");
      expect(find.byType(FileText), findsNothing);
      expect(find.byType(SelectionArea), findsOneWidget);
      expect(_scrolled(tester).pixels, 600);

      await _edit(tester);
      await _type(tester, "x");
      _scrolled(tester).jumpTo(100);
      await _tap(tester, "Save");
      t.shows(source, save: _saving, path: "notes/a.md");
      t.shows(
        "saved",
        path: "notes/a.md",
        version: "v2",
        markdown: [
          for (final text in paragraphs)
            ParagraphMdBlock(inlines: [TextInline(text: "x$text")]),
        ],
      );
      await tester.pumpAndSettle();
      expect(find.byType(FileText), findsNothing);
      expect(_scrolled(tester).pixels, 600);
    });

    testWidgets(
      "says whose text it is to a screen reader, while it is edited",
      (tester) async {
        final semantics = tester.ensureSemantics();
        await _open(tester, "one");
        expect(find.bySemanticsLabel("Text of a.txt"), findsNothing);
        await _edit(tester);
        final node = tester.getSemantics(
          find.bySemanticsLabel("Text of a.txt"),
        );
        expect(node.flagsCollection.isTextField, isTrue);
        semantics.dispose();
      },
    );

    testWidgets("is read-only to a screen reader while it saves", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final t = await _open(tester, "one");
      bool readOnly() {
        final flags = tester
            .getSemantics(find.bySemanticsLabel("Text of a.txt"))
            .flagsCollection;
        expect(flags.isTextField, isTrue);
        return flags.isReadOnly;
      }

      await _edit(tester);
      await _type(tester, "x");
      expect(readOnly(), isFalse);
      await _tap(tester, "Save");
      t.shows("one", save: _saving);
      await tester.pump();
      expect(_word(tester), "Saving");
      expect(readOnly(), isTrue);
      t.shows("one", save: _failed);
      await tester.pumpAndSettle();
      expect(readOnly(), isFalse);
      semantics.dispose();
    });
  });

  group("the head", () {
    testWidgets("has buttons of one height at standard text, with an icon or a "
        "spinner too", (tester) async {
      void low(List<String> labels) {
        for (final label in labels) {
          final drawn = find.descendant(
            of: _button(label),
            matching: find.byType(Material),
          );
          expect(tester.getSize(drawn).height, 24, reason: label);
        }
      }

      await _open(tester, "one");
      low(["Edit", "Download"]);
      await _edit(tester);
      low(["Cancel", "Save"]);
    });

    testWidgets("has one size for both sets of buttons, and one Save for each "
        "word", (tester) async {
      final t = await _open(tester, "one");
      Rect head() => tester.getRect(
        find
            .ancestor(of: find.text("Download"), matching: find.byType(Wrap))
            .last,
      );
      final was = head();
      await _edit(tester);
      expect(head(), was);
      expect(_button("Download"), findsNothing);
      final cancel = tester.getRect(_button("Cancel"));
      final save = tester.getRect(_save);

      await _type(tester, "x");
      await tester.tap(_save);
      await tester.pump();
      expect(_word(tester), "Saving");
      t.shows("one", save: const SavingFileSaveState(waking: true));
      await tester.pump();
      expect(_word(tester), "Waking");
      expect(tester.getRect(_button("Cancel")), cancel);
      expect(tester.getRect(_save), save);
      expect(head(), was);
    });

    testWidgets("stays at the top over a text, with a line under it once the "
        "page has scrolled", (tester) async {
      await _open(tester, _long);
      final line = find.byWidgetPredicate(
        (widget) =>
            widget is DecoratedBox &&
            widget.position == DecorationPosition.foreground &&
            widget.decoration is BoxDecoration &&
            (widget.decoration as BoxDecoration).border is Border &&
            ((widget.decoration as BoxDecoration).border! as Border)
                    .bottom
                    .width ==
                1,
      );
      expect(line, findsNothing);
      _scrolled(tester).jumpTo(1000);
      await tester.pump();
      expect(line, findsOneWidget);
      expect(_button("Edit").hitTestable(), findsOneWidget);
      expect(
        tester.getTopLeft(line).dy,
        tester.getTopLeft(find.byType(CustomScrollView)).dy,
      );
    });

    testWidgets("takes no second press of a double click", (tester) async {
      final t = await _open(tester, "one");
      final at = tester.getCenter(_button("Edit"));
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 100));
      expect(_editing(tester), isTrue);
      // On Cancel, which came under the pointer.
      expect(tester.getRect(_whole("Cancel")).contains(at), isTrue);
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 250));
      expect(_editing(tester), isTrue);
      await tester.tapAt(at);
      await tester.pump();
      expect(_editing(tester), isFalse);
      // Nor of one on Cancel.
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 350));
      expect(_editing(tester), isFalse);

      // For a second after a save, Download takes none, as Edit does.
      await _edit(tester);
      await _type(tester, "x");
      await _tap(tester, "Save");
      t.shows("one", save: _saving);
      t.shows("xone", version: "v2");
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 900));
      await tester.tap(find.text("Download"), warnIfMissed: false);
      await tester.pump();
      expect(t.saver.suggested, isEmpty);
      await tester.pump(const Duration(milliseconds: 200));
      await tester.tap(_button("Download"));
      await tester.pump();
      expect(t.saver.suggested, ["a.txt"]);
    });
  });

  group("a save", () {
    testWidgets("sends the text, takes no change meanwhile, and ends the edit "
        "as it lands", (tester) async {
      final t = await _open(tester, "one\n");
      await _edit(tester);
      FilledButton save() => tester.widget<FilledButton>(_save);
      expect(save().onPressed, isNull);
      await _type(tester, "x");
      expect(save().onPressed, isNotNull);
      await _tap(tester, "Save");
      expect(t.saves, [
        const SaveFileIntent(
          home: "cloud",
          path: _path,
          text: "xone\n",
          base: "v1",
        ),
      ]);
      expect(save().onPressed, isNull);
      expect(tester.widget<OutlinedButton>(_button("Cancel")).enabled, isFalse);

      await _type(tester, "y");
      expect(_box(tester).text, "xone");
      // The selection still moves.
      _box(tester).selection = const TextSelection.collapsed(offset: 4);
      await tester.pump();
      t.shows("one\n", save: _saving);
      await _type(tester, "y");
      expect(_box(tester).text, "xone");

      t.shows("xone\n", version: "v2");
      await tester.pumpAndSettle();
      expect(_editing(tester), isFalse);
      expect(_box(tester).text, "xone");
      expect(_button("Edit"), findsOneWidget);
    });

    testWidgets("sends pasted Windows' line ends as plain ones", (
      tester,
    ) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      await _type(tester, "x\r\ny");
      expect(_box(tester).text, "x\nyone");
      await _tap(tester, "Save");
      expect(t.saves.single.text, "x\nyone");
    });

    testWidgets("that fails says why, and the edit goes on, the focus in the "
        "text", (tester) async {
      final t = await _open(tester, "one", window: _window);
      await _edit(tester);
      await _type(tester, "x");
      await _tap(tester, "Save");
      _field(tester).widget.focusNode.unfocus();
      t.shows("one", save: _saving);
      await tester.pump();
      expect(_field(tester).widget.focusNode.hasFocus, isFalse);
      t.shows("one", save: _failed);
      await tester.pumpAndSettle();
      expect(find.text(_why), findsOneWidget);
      expect(_editing(tester), isTrue);
      expect(_word(tester), "Save");
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);
    }, variant: desktop);

    for (final (where, window) in _layouts) {
      testWidgets("that the core refuses says why once, $where, and the edit "
          "goes on", (tester) async {
        // Over the whole app, whose own bar says the errors left to it.
        final t = await _open(tester, "one", window: window, inApp: true);
        await _edit(tester);
        await _type(tester, "x");
        await _tap(tester, "Save");
        const why = "This text is too long to save.";
        const error = ErrorView(kind: ErrorKind.other, message: why);
        t.t.apply(const ErrorUpdate(error: error));
        await _pass(tester);
        expect(find.text(why), findsOneWidget);
        expect(
          find.descendant(of: find.byType(FilesPage), matching: find.text(why)),
          findsOneWidget,
        );
        expect(_editing(tester), isTrue);
        expect(_box(tester).text, "xone");
        expect(_word(tester), "Save");
      });
    }

    testWidgets("that finds the file changed asks what to do", (tester) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      await _type(tester, "x");

      Future<void> finds(Newer newer) async {
        await tester.pump(const Duration(milliseconds: 300));
        await tester.tap(_save);
        t.shows("one", save: _saving);
        t.shows("one", save: const ChangedFileSaveState(), newer: newer);
        await tester.pumpAndSettle();
      }

      await finds(Newer.changed);
      expect(find.text("a.txt changed since you opened it"), findsOneWidget);
      // On a phone they stack, the last on top.
      double top(String label) => tester.getTopLeft(find.text(label)).dy;
      expect(top("Replace file"), lessThan(top("Discard changes")));
      expect(top("Discard changes"), lessThan(top("Keep editing")));
      await _tap(tester, "Keep editing");
      expect(_editing(tester), isTrue);
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);

      // The system's back keeps editing.
      await finds(Newer.gone);
      expect(find.text("a.txt no longer exists"), findsOneWidget);
      expect(find.text("Save as new file"), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);

      await finds(Newer.changed);
      final reads = t.reads;
      await _tap(tester, "Discard changes");
      expect(_editing(tester), isFalse);
      expect(_box(tester).text, "one");
      expect(t.reads, reads + 1);
      expect(find.byType(FilesPage), findsOneWidget);
    });
  });

  group("leaving an edit", () {
    /// Each way off the open file, with what tells that it was taken.
    final ways = <String, Future<void> Function(WidgetTester)>{
      "the trail": (tester) =>
          tester.tap(find.widgetWithText(TextButton, "notes")),
      "the way back": (tester) async {
        final back = find.text("Back to notes");
        await tester.ensureVisible(back);
        await tester.tap(back);
      },
      "the system's back": (tester) => tester.binding.handlePopRoute(),
      "the close button": (tester) => tester.tap(find.byTooltip("Close")),
      "another home": (tester) async {
        await tester.tap(find.byTooltip("Home"));
        await tester.pumpAndSettle();
        await tester.tap(find.text("Work laptop").last);
      },
    };

    for (final MapEntry(key: name, value: take) in ways.entries) {
      testWidgets("by $name asks about changes first", (tester) async {
        final t = await _open(tester, "one");
        bool left() => t.t.dispatched.any((i) => i is CloseFileIntent);
        await _edit(tester);
        await _type(tester, "x");
        await take(tester);
        await tester.pumpAndSettle();
        expect(find.text("Discard changes?"), findsOneWidget);
        expect(
          find.text("Your changes to a.txt aren't saved."),
          findsOneWidget,
        );
        await _tap(tester, "Keep editing");
        expect(_editing(tester), isTrue);
        expect(_box(tester).text, "xone");
        expect(_field(tester).widget.focusNode.hasFocus, isTrue);
        expect(left(), isFalse);

        await take(tester);
        await tester.pumpAndSettle();
        await _tap(tester, "Discard");
        expect(left(), isTrue);
        expect(find.byType(FileText), findsNothing);
      });
    }

    testWidgets("asks nothing with nothing at stake", (tester) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      await tester.tap(find.widgetWithText(TextButton, "notes"));
      await tester.pump();
      expect(find.byType(AlertDialog), findsNothing);
      expect(t.t.dispatched.whereType<CloseFileIntent>(), hasLength(1));
      expect(find.byType(FileText), findsNothing);
    });

    /// An edit whose save is under way, asked to leave by the trail.
    Future<_Files> midSave(WidgetTester tester) async {
      final t = await _open(tester, "one", window: _window);
      await _edit(tester);
      await _type(tester, "x");
      await _tap(tester, "Save");
      t.shows("one", save: _saving);
      await tester.tap(find.widgetWithText(TextButton, "notes"));
      await _pass(tester);
      expect(find.text("a.txt is still saving"), findsOneWidget);
      expect(
        find.text(
          "If you leave now and the save fails, your changes are lost.",
        ),
        findsOneWidget,
      );
      return t;
    }

    testWidgets("mid-save asks, and Stay stays", (tester) async {
      await midSave(tester);
      await tester.tap(find.text("Stay"));
      await _pass(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);
    });

    testWidgets("mid-save asks, and Leave leaves", (tester) async {
      final t = await midSave(tester);
      await tester.tap(find.text("Leave"));
      await _pass(tester);
      expect(find.byType(FileText), findsNothing);
      expect(t.t.dispatched.whereType<CloseFileIntent>(), hasLength(1));
      expect(find.byType(FilesPage), findsOneWidget);
    });

    testWidgets("mid-save, the question answers itself: leave once the save "
        "lands", (tester) async {
      final t = await midSave(tester);
      t.shows("xone", version: "v2");
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.byType(FileText), findsNothing);
      expect(t.t.dispatched.whereType<CloseFileIntent>(), hasLength(1));
      expect(find.byType(FilesPage), findsOneWidget);
    });

    testWidgets("mid-save, the question answers itself: stay once the save "
        "fails", (tester) async {
      final t = await midSave(tester);
      t.shows("one", save: _failed);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);
      expect(find.text(_why), findsOneWidget);
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);
    }, variant: desktop);

    testWidgets("mid-save, the question gives way to the one about a file "
        "that the save found changed", (tester) async {
      final t = await midSave(tester);
      t.shows("one", save: const ChangedFileSaveState(), newer: Newer.changed);
      await tester.pumpAndSettle();
      expect(find.text("a.txt is still saving"), findsNothing);
      expect(find.text("a.txt changed since you opened it"), findsOneWidget);
      await _tap(tester, "Keep editing");
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);
    });

    testWidgets("Refresh and Show new version ask about changes, then read "
        "the file, but do nothing mid-save", (tester) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      await _type(tester, "x");
      t.shows("one", newer: Newer.changed);
      await tester.pump();
      final reads = t.reads;
      for (final press in [
        () => tester.tap(find.byTooltip("Refresh")),
        () => tester.tap(find.text("Show new version")),
      ]) {
        await press();
        await tester.pumpAndSettle();
        expect(find.text("Discard changes?"), findsOneWidget);
        await _tap(tester, "Keep editing");
        expect(t.reads, reads);
      }

      await _tap(tester, "Save");
      t.shows("one", newer: Newer.changed, save: _saving);
      await _pass(tester);
      await tester.tap(find.byTooltip("Refresh"));
      await tester.tap(find.text("Show new version"));
      await _pass(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);
      expect(t.reads, reads);
      t.shows("one", newer: Newer.changed, save: _failed);
      await tester.pumpAndSettle();

      // The bar that says why is over it for its time.
      await _sayingGone(tester);
      await tester.tap(find.text("Show new version"));
      await tester.pumpAndSettle();
      await _tap(tester, "Discard");
      expect(_editing(tester), isFalse);
      expect(t.reads, reads + 1);
    });
  });

  group("a link that opens Files", () {
    for (final (where, window) in _layouts) {
      testWidgets("over an edit with changes asks about them first, $where", (
        tester,
      ) async {
        final t = await _open(tester, "one", window: window);
        await _edit(tester);
        await _type(tester, "x");
        _link(tester, t.t.store);
        await _pass(tester);
        expect(find.text("Discard changes?"), findsOneWidget);
        await _tap(tester, "Keep editing");
        expect(_pages, findsOneWidget);
        expect(_editing(tester), isTrue);
        expect(_box(tester).text, "xone");
        expect(t.asked(_other), isFalse);

        _link(tester, t.t.store);
        await _pass(tester);
        await _tap(tester, "Discard");
        expect(editsOf(t.t.store).editing, isFalse);
        expect(_pages, findsNWidgets(2));
        expect(t.asked(_other), isTrue);
      });

      testWidgets("over an edit with no changes ends it, $where", (
        tester,
      ) async {
        final t = await _open(tester, "one", window: window);
        await _edit(tester);
        _link(tester, t.t.store);
        await _pass(tester);
        expect(find.byType(AlertDialog), findsNothing);
        expect(editsOf(t.t.store).editing, isFalse);
        expect(_pages, findsNWidgets(2));
        expect(t.asked(_other), isTrue);
      });

      testWidgets("over an edit that saves asks whether to leave it, $where", (
        tester,
      ) async {
        final t = await _open(tester, "one", window: window);
        await _edit(tester);
        await _type(tester, "x");
        await _tap(tester, "Save");
        t.shows("one", save: _saving);
        _link(tester, t.t.store);
        await _pass(tester);
        expect(find.text("a.txt is still saving"), findsOneWidget);
        await _tap(tester, "Stay");
        expect(_pages, findsOneWidget);
        expect(_editing(tester), isTrue);
        expect(t.asked(_other), isFalse);

        _link(tester, t.t.store);
        await _pass(tester);
        await _tap(tester, "Leave");
        expect(editsOf(t.t.store).editing, isFalse);
        expect(_pages, findsNWidgets(2));
        expect(t.asked(_other), isTrue);
      });

      testWidgets("with no edit opens it at once, $where", (tester) async {
        final t = await _open(tester, "one", window: window);
        await tester.tap(find.byTooltip("Close"));
        await tester.pumpAndSettle();
        final navigator = tester.state<NavigatorState>(find.byType(Navigator));
        expect(navigator.canPop(), isFalse);
        _link(tester, t.t.store);
        // Before anything is waited for.
        expect(navigator.canPop(), isTrue);
        await tester.pump();
        expect(_pages, findsOneWidget);
      });
    }
  });

  group("a quit", () {
    /// Opens a file of "one", and types an "x" before it.
    Future<_Files> typedIn(
      WidgetTester tester, {
      Size window = _window,
      bool inApp = true,
    }) async {
      final t = await _open(tester, "one", window: window, inApp: inApp);
      await _edit(tester);
      await _type(tester, "x");
      return t;
    }

    /// The same, with its save under way.
    Future<_Files> midSave(WidgetTester tester, {bool inApp = true}) async {
      final t = await typedIn(tester, inApp: inApp);
      await _tap(tester, "Save");
      t.shows("one", save: _saving);
      await tester.pump();
      return t;
    }

    /// No question shows, and the edit goes on, with what was typed.
    void goesOn(WidgetTester tester) {
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);
      expect(_box(tester).text, "xone");
    }

    testWidgets("goes on with no edit, and with one that has no changes", (
      tester,
    ) async {
      final calls = macWindow(tester);
      await _open(tester, "one", window: _window, inApp: true);
      expect(await systemQuits(tester), "exit");
      await _pass(tester);
      expect(find.byType(AlertDialog), findsNothing);

      await _edit(tester);
      expect(await systemQuits(tester), "exit");
      await _pass(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(calls, isEmpty);
    }, variant: desktop);

    for (final (where, window) in _layouts) {
      testWidgets("over changes is called off at once, and asks about them in "
          "the window, $where", (tester) async {
        final calls = macWindow(tester);
        await typedIn(tester, window: window);
        expect(await systemQuits(tester), "cancel");
        await _pass(tester);
        expect(find.text("Discard changes?"), findsOneWidget);
        expect(calls, ["show"]);
        await _tap(tester, "Keep editing");
        goesOn(tester);
      }, variant: desktop);
    }

    testWidgets("asked for again while its question shows opens no second one, "
        "and shows the window again", (tester) async {
      final calls = macWindow(tester);
      await typedIn(tester);
      for (final shown in [
        ["show"],
        ["show", "show"],
      ]) {
        expect(await systemQuits(tester), "cancel");
        await _pass(tester);
        expect(find.byType(AlertDialog), findsOneWidget);
        expect(calls, shown);
      }
      await _tap(tester, "Keep editing");
      goesOn(tester);
    }, variant: desktop);

    testWidgets("while the page's own question shows is called off, asks no "
        "other, and shows the window", (tester) async {
      final calls = macWindow(tester);
      await typedIn(tester);
      await _press(tester, LogicalKeyboardKey.escape);
      expect(find.text("Discard changes?"), findsOneWidget);
      expect(await systemQuits(tester), "cancel");
      await _pass(tester);
      expect(find.byType(AlertDialog), findsOneWidget);
      expect(calls, ["show"]);
      await _tap(tester, "Keep editing");
      goesOn(tester);
    }, variant: desktop);

    testWidgets("mid-save asks whether to leave, and Stay stays", (
      tester,
    ) async {
      macWindow(tester);
      await midSave(tester);
      expect(await systemQuits(tester), "cancel");
      await _pass(tester);
      expect(find.text("a.txt is still saving"), findsOneWidget);
      await _tap(tester, "Stay");
      goesOn(tester);
      expect(_word(tester), "Saving");
    }, variant: desktop);

    testWidgets("asks over a chat that is over the edit", (tester) async {
      macWindow(tester);
      final t = await typedIn(tester, window: _phone);
      _menu(tester, "New Chat");
      await _pass(tester);
      expect(find.byType(FilesPage), findsNothing);
      expect(_pages, findsOneWidget);

      expect(await systemQuits(tester), "cancel");
      await _pass(tester);
      expect(find.text("Discard changes?").hitTestable(), findsOneWidget);
      await _tap(tester, "Keep editing");
      expect(find.byType(AlertDialog), findsNothing);
      expect(editsOf(t.t.store).atStake, isTrue);
    }, variant: desktop);

    final others = TargetPlatformVariant({
      TargetPlatform.windows,
      TargetPlatform.linux,
    });

    // With the window's channel unmocked, as only the Mac has it.
    testWidgets("over changes asks about them on the other desktops", (
      tester,
    ) async {
      await typedIn(tester);
      expect(await systemQuits(tester), "cancel");
      await _pass(tester);
      expect(find.text("Discard changes?"), findsOneWidget);
      await _tap(tester, "Keep editing");
      goesOn(tester);
    }, variant: others);

    testWidgets("asks for no window on the other desktops", (tester) async {
      final calls = macWindow(tester);
      final t = await typedIn(tester, inApp: false);
      await onQuitAsked(
        t.t.store,
        mayLoseIncognito: () async => false,
        quit: () {},
      );
      await _pass(tester);
      expect(find.text("Discard changes?"), findsOneWidget);
      expect(calls, isEmpty);
    }, variant: others);

    /// Asks to quit `t`'s app, which is called off for a question. Gives how
    /// many times the app has quit since.
    Future<int Function()> asks(WidgetTester tester, _Files t) async {
      var quits = 0;
      final answer = await onQuitAsked(
        t.t.store,
        mayLoseIncognito: () async => false,
        quit: () => quits++,
      );
      expect(answer, AppExitResponse.cancel);
      await _pass(tester);
      expect(find.byType(AlertDialog), findsOneWidget);
      expect(quits, 0);
      return () => quits;
    }

    testWidgets("comes of Discard, and not of Keep editing", (tester) async {
      final t = await typedIn(tester, inApp: false);
      final kept = await asks(tester, t);
      await _tap(tester, "Keep editing");
      goesOn(tester);
      expect(kept(), 0);

      final discarded = await asks(tester, t);
      await _tap(tester, "Discard");
      expect(editsOf(t.t.store).editing, isFalse);
      expect((kept(), discarded()), (0, 1));
    });

    testWidgets("doesn't come of Discard in the page's own question", (
      tester,
    ) async {
      macWindow(tester);
      final t = await typedIn(tester, inApp: false);
      await _press(tester, LogicalKeyboardKey.escape);
      final quits = await asks(tester, t);
      await _tap(tester, "Discard");
      expect(find.byType(AlertDialog), findsNothing);
      expect(editsOf(t.t.store).editing, isFalse);
      expect(quits(), 0);
    }, variant: desktop);

    testWidgets("mid-save comes of Leave", (tester) async {
      final t = await midSave(tester, inApp: false);
      final quits = await asks(tester, t);
      await _tap(tester, "Leave");
      expect(editsOf(t.t.store).editing, isFalse);
      expect(quits(), 1);
    });

    testWidgets("mid-save comes of the save as it lands", (tester) async {
      final t = await midSave(tester, inApp: false);
      final quits = await asks(tester, t);
      t.shows("xone", version: "v2");
      await _pass(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(editsOf(t.t.store).editing, isFalse);
      expect(quits(), 1);
    });

    testWidgets("mid-save is off once the save fails", (tester) async {
      final t = await midSave(tester, inApp: false);
      final quits = await asks(tester, t);
      t.shows("one", save: _failed);
      await _pass(tester);
      goesOn(tester);
      expect(quits(), 0);
    });

    testWidgets("is the system's own with nothing at stake", (tester) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      var quits = 0;
      final answer = await onQuitAsked(
        t.t.store,
        mayLoseIncognito: () async => false,
        quit: () => quits++,
      );
      await _pass(tester);
      expect(answer, AppExitResponse.exit);
      expect(quits, 0);
      expect(_editing(tester), isTrue);
    });
  });

  group("on a desktop", () {
    for (final (where, window) in [
      ("in the dialog", _window),
      ("as a page", const Size(390, 800)),
    ]) {
      testWidgets("Escape cancels and Command-S saves, $where", (tester) async {
        final t = await _open(tester, "one", window: window);
        await _edit(tester);
        await _type(tester, "x");
        await _press(tester, LogicalKeyboardKey.escape);
        expect(find.text("Discard changes?"), findsOneWidget);
        // Its own Escape keeps editing.
        await _press(tester, LogicalKeyboardKey.escape);
        expect(find.byType(AlertDialog), findsNothing);
        expect(_editing(tester), isTrue);

        await _press(tester, LogicalKeyboardKey.keyS, meta: true);
        expect(t.saves, hasLength(1));
        // It saves: Escape does nothing.
        await _press(tester, LogicalKeyboardKey.escape);
        expect(find.byType(AlertDialog), findsNothing);
        t.shows("one", save: _saving);
        t.shows("xone", version: "v2");
        await tester.pumpAndSettle();
        expect(_editing(tester), isFalse);
        expect(_focused("Edit"), isTrue);

        // With nothing changed, it just ends, the focus on Edit.
        await _edit(tester);
        await _press(tester, LogicalKeyboardKey.escape);
        expect(_editing(tester), isFalse);
        expect(find.byType(FilesPage), findsOneWidget);
        expect(_focused("Edit"), isTrue);
      }, variant: desktop);
    }

    testWidgets("a held Escape acts once", (tester) async {
      await _open(tester, "one", window: _window);
      const escape = LogicalKeyboardKey.escape;
      Future<void> repeats() async {
        for (var i = 0; i < 3; i++) {
          await tester.sendKeyRepeatEvent(escape);
          await _pass(tester);
        }
      }

      await _edit(tester);
      await _type(tester, "x");
      await tester.sendKeyDownEvent(escape);
      await _pass(tester);
      await repeats();
      expect(find.text("Discard changes?"), findsOneWidget);
      expect(_editing(tester), isTrue);
      await tester.sendKeyUpEvent(escape);
      // Pressed anew, it answers the question.
      await _press(tester, escape);
      expect(find.byType(AlertDialog), findsNothing);
      expect(_editing(tester), isTrue);

      // With nothing to ask, it ends the edit and leaves the dialog open,
      // with the focus on nothing too, where Escape would close it.
      await _tap(tester, "Cancel");
      await _tap(tester, "Discard");
      await _edit(tester);
      await tester.tap(find.text("Files").last);
      await tester.pump();
      await tester.sendKeyDownEvent(escape);
      await tester.pump();
      expect(_editing(tester), isFalse);
      FocusManager.instance.primaryFocus!.unfocus();
      await repeats();
      expect(find.byType(FilesPage), findsOneWidget);
      await tester.sendKeyUpEvent(escape);
      await _press(tester, escape);
      expect(find.byType(FilesPage), findsNothing);
    }, variant: desktop);

    testWidgets("the keys work with the focus on nothing, and a press outside "
        "the dialog cancels the edit alone", (tester) async {
      final t = await _open(tester, "one", window: _window);
      await _edit(tester);
      await _type(tester, "x");
      // A press on the page, off the text and the head, takes the focus.
      await tester.tap(find.text("Files").last);
      await tester.pump();
      expect(_field(tester).widget.focusNode.hasFocus, isFalse);
      await _press(tester, LogicalKeyboardKey.keyS, meta: true);
      expect(t.saves, hasLength(1));
      t.shows("one", save: _saving);
      t.shows("one", save: _failed);
      await tester.pumpAndSettle();

      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect(find.text("Discard changes?"), findsOneWidget);
      await _tap(tester, "Discard");
      expect(_editing(tester), isFalse);
      expect(find.byType(FilesPage), findsOneWidget);
      expect(_focused("Edit"), isTrue);

      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect(find.byType(FilesPage), findsNothing);
    }, variant: desktop);

    testWidgets("undo doesn't go back past Edit, nor bring back an edit that "
        "ended", (tester) async {
      await _open(tester, "one", window: _window);
      Future<void> undo() =>
          _press(tester, LogicalKeyboardKey.keyZ, meta: true);
      await _edit(tester);
      await tester.pump(const Duration(seconds: 1));
      await _type(tester, "x");
      await tester.pump(const Duration(seconds: 1));
      expect(_box(tester).text, "xone");
      await undo();
      expect(_box(tester).text, "one");
      await undo();
      expect(_box(tester).text, "one");

      await _type(tester, "y");
      await tester.pump(const Duration(seconds: 1));
      await _tap(tester, "Cancel");
      await _tap(tester, "Discard");
      expect(_box(tester).text, "one");
      await _edit(tester);
      await undo();
      expect(_box(tester).text, "one");
    }, variant: desktop);

    testWidgets("undo goes back to the text at Edit, after an edit that "
        "changed nothing, with text selected, or after a save", (tester) async {
      final t = await _open(tester, "one", window: _window);
      Future<void> undo() =>
          _press(tester, LogicalKeyboardKey.keyZ, meta: true);
      await _edit(tester);
      await _tap(tester, "Cancel");
      await _edit(tester);
      await _type(tester, "x");
      await tester.pump(const Duration(seconds: 1));
      await undo();
      expect(_box(tester).text, "one");
      await _tap(tester, "Cancel");

      final word = tester.getTopLeft(find.byType(EditableText));
      final drag = await tester.startGesture(
        word + const Offset(1, 8),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      await drag.moveTo(word + const Offset(200, 8));
      await drag.up();
      await tester.pumpAndSettle();
      expect(_box(tester).selection.textInside("one"), "one");
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);
      await _edit(tester);
      expect(_box(tester).selection.textInside("one"), "one");
      await _type(tester, "x");
      expect(_box(tester).text, "x");
      await tester.pump(const Duration(seconds: 1));
      await undo();
      expect(_box(tester).text, "one");

      await _type(tester, "y");
      final typed = _box(tester).text;
      expect(typed, isNot("one"));
      await tester.pump(const Duration(seconds: 1));
      await _tap(tester, "Save");
      t.shows("one", save: _saving);
      t.shows(typed, version: "v2");
      await tester.pumpAndSettle();
      expect(_editing(tester), isFalse);
      await _edit(tester);
      await undo();
      expect(_box(tester).text, typed);
    }, variant: desktop);

    testWidgets("a press on Save leaves the text its focus", (tester) async {
      await _open(tester, "one", window: _window);
      await _edit(tester);
      await _type(tester, "x");
      await _tap(tester, "Save");
      expect(_field(tester).widget.focusNode.hasFocus, isTrue);
    }, variant: desktop);
  });

  group("the bars under a text", () {
    testWidgets("say that its file changed, or why its home can't be asked, "
        "and move nothing", (tester) async {
      final t = await _open(tester, _long);
      final end = _scrolled(tester).maxScrollExtent;
      _scrolled(tester).jumpTo(end);
      await tester.pump();
      final was = _places(tester);

      t.shows(_long, newer: Newer.gone);
      await tester.pumpAndSettle();
      final gone = find.text("This file no longer exists.");
      expect(gone.hitTestable(), findsOneWidget);
      expect(_places(tester), was);
      final room = _scrolled(tester).maxScrollExtent - end;
      expect(room, greaterThan(40));

      // Its room stays as it goes.
      _scrolled(tester).jumpTo(end + room);
      await tester.pump();
      final under = _places(tester);
      t.shows(_long);
      await tester.pumpAndSettle();
      expect(gone, findsNothing);
      expect(_places(tester), under);
      expect(_scrolled(tester).maxScrollExtent, end + room);

      // Another file starts with none.
      _scrolled(tester).jumpTo(0);
      await tester.pump();
      await tester.tap(find.widgetWithText(TextButton, "notes"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("b.txt"));
      await tester.pump();
      t.shows(_long, path: "notes/b.txt");
      await tester.pumpAndSettle();
      expect(_scrolled(tester).maxScrollExtent, end);
    });

    testWidgets("hold why a home can't be asked, whatever becomes of it, over "
        "an edit that goes on", (tester) async {
      final t = await _open(tester, "one");
      await _edit(tester);
      await _type(tester, "x");
      final was = _places(tester);

      t.shows("one", home: const AsleepHomeState());
      await tester.pumpAndSettle();
      expect(find.textContaining("Cloud is asleep."), findsOneWidget);
      expect(find.text("Wake now"), findsOneWidget);
      t.shows(
        "",
        home: const UnpairedHomeState(pairing: NeedsCodePairingState()),
        state: const FailedFileState(why: _why),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining("Pair this device with"), findsOneWidget);
      expect(find.text("Pair this device"), findsNothing);
      expect(find.text(_why), findsNothing);
      // Its home leaves the account.
      t.t.apply(HomesUpdate(homes: [homes.last]));
      await tester.pumpAndSettle();
      expect(_editing(tester), isTrue);
      expect(_box(tester).text, "xone");
      expect(_places(tester), was);
      expect(find.text("a.txt"), findsWidgets);
    });

    testWidgets("show a copy's note there too, but over a picture", (
      tester,
    ) async {
      final t = await _open(tester, "one");
      const copy = CopyView(matchedAt: 1795046400000);
      t.shows("one", home: const AsleepHomeState(), copy: copy);
      await tester.pumpAndSettle();
      final note = find.textContaining("This is your copy from");
      expect(
        tester.getTopLeft(note).dy,
        greaterThan(tester.getBottomLeft(find.byType(FileText)).dy),
      );

      final svg = await _open(
        tester,
        '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>',
        path: "notes/a.svg",
      );
      svg.shows(
        '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>',
        path: "notes/a.svg",
        home: const AsleepHomeState(),
        copy: copy,
      );
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(note).dy,
        lessThan(tester.getTopLeft(_button("Download")).dy),
      );
    });
  });

  group("nothing moves", () {
    final texts = <String, String>{
      "long lines that wrap":
          "Short\n${"many words in a line " * 30}\n"
          "${"x" * 300}\nend\n",
      "a file longer than the window": _long,
      "tabs": "a\tb\n\tone\t2\n\t\tthree\n",
      "an empty file": "",
      "no line end at the end": "one\ntwo",
      "Windows' line ends": "one\r\ntwo\r\n\r\nthree\r\n",
    };
    for (final (where, window) in [
      ("on a phone", _phone),
      ("in a dialog", _window),
    ]) {
      for (final MapEntry(key: what, value: text) in texts.entries) {
        testWidgets("$where, with $what", (tester) async {
          final t = await _open(tester, text, window: window);
          if (text == _long) {
            _scrolled(tester).jumpTo(
              (_scrolled(tester).maxScrollExtent / 2).roundToDouble() + 7,
            );
            await tester.pump();
          }
          final was = _places(tester);
          await _edit(tester);
          expect(_places(tester), was, reason: "after Edit");
          await _tap(tester, "Cancel");
          expect(_places(tester), was, reason: "after Cancel");

          await _edit(tester);
          await _type(tester, "x");
          await tester.pumpAndSettle();
          expect(_places(tester), was, reason: "after a letter");
          await _tap(tester, "Save");
          expect(_places(tester), was, reason: "while it saves");
          final saved = t.saves.single.text;
          t.shows(text, save: _saving);
          await tester.pump();
          expect(_places(tester), was, reason: "as the home says so");
          t.shows(
            text.contains("\r\n") ? saved.replaceAll("\n", "\r\n") : saved,
            version: "v2",
          );
          await tester.pumpAndSettle();
          expect(_editing(tester), isFalse);
          expect(_places(tester), was, reason: "after the save");
        });
      }
    }

    testWidgets("a line wraps where a longer file's does", (tester) async {
      final text = "Short\n${"many words in a line " * 30}\n${"x" * 300}\nend";
      final t = await _open(tester, text);
      final field = tester.getRect(find.byType(FileText));
      final editable = _text(tester);
      final wraps = [
        for (var i = 0; i < text.length; i++)
          if (text[i] != "\n")
            editable
                .getBoxesForSelection(
                  TextSelection(baseOffset: i, extentOffset: i + 1),
                )
                .first
                .left,
      ];

      t.shows(text, size: maxEdit + 1);
      await tester.pump();
      expect(find.byType(FileText), findsNothing);
      final piece = find.textContaining("many words");
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: piece, matching: find.byType(RichText)),
      );
      expect([
        for (var i = 0; i < text.length; i++)
          if (text[i] != "\n")
            paragraph
                .getBoxesForSelection(
                  TextSelection(baseOffset: i, extentOffset: i + 1),
                )
                .first
                .left,
      ], wraps);
      final box = tester.getRect(
        find.ancestor(of: piece, matching: find.byType(Container)).first,
      );
      // Its head is lower, without Edit, where that wrapped.
      expect((box.left, box.size), (field.left, field.size));
    });

    testWidgets("with a phone's keyboard up, the caret at a long file's end "
        "and Save show above it", (tester) async {
      await _open(tester, _long);
      await _edit(tester);
      tester.view.viewInsets = const FakeViewPadding(bottom: 336);
      await tester.pumpAndSettle();
      _box(tester).selection = TextSelection.collapsed(
        offset: _box(tester).text.length,
      );
      await _type(tester, "\nx");
      await tester.pumpAndSettle();
      final height = _text(tester).preferredLineHeight;
      final caret = _lineTop(tester, _box(tester).selection.baseOffset);
      expect(caret + height, lessThan(800 - 336));
      expect(caret, greaterThan(_headBottom(tester)));
      expect(tester.getRect(_save).bottom, lessThan(800 - 336));
      expect(_save.hitTestable(), findsOneWidget);
    });
  });

  group("reading", () {
    testWidgets("a file and its folder each begin at the top", (tester) async {
      final t = await _open(tester, "one");
      t.others = [for (var i = 0; i < 60; i++) "c$i.txt"];
      t.shows("one");
      await tester.tap(find.widgetWithText(TextButton, "notes"));
      await tester.pumpAndSettle();
      _scrolled(tester).jumpTo(1000);
      await tester.pumpAndSettle();

      final entry = find.byType(ListTile).hitTestable().at(2);
      final name = tester
          .widget<Text>(
            find.descendant(of: entry, matching: find.byType(Text)).first,
          )
          .data!;
      await tester.tap(entry);
      t.shows(_long, path: "notes/$name");
      await tester.pumpAndSettle();
      expect(find.byType(FileText), findsOneWidget);
      expect(_scrolled(tester).pixels, 0);

      _scrolled(tester).jumpTo(_scrolled(tester).maxScrollExtent);
      await tester.pumpAndSettle();
      await tester.tap(find.text("Back to notes"));
      await tester.pumpAndSettle();
      expect(find.byType(FileText), findsNothing);
      expect(_scrolled(tester).pixels, 0);
      expect(find.text("b.txt").hitTestable(), findsOneWidget);
    });

    testWidgets("a tap or an arrow key moves nothing, and a page key scrolls "
        "the page, as it does in an edit", (tester) async {
      await _open(tester, _long, window: _window);
      await tester.tapAt(tester.getCenter(find.byType(CustomScrollView)));
      await tester.pumpAndSettle();
      await _press(tester, LogicalKeyboardKey.arrowDown);
      await _press(tester, LogicalKeyboardKey.space);
      expect(_scrolled(tester).pixels, 0);
      expect(_box(tester).text, _long.trimRight());

      Future<void> pages() async {
        final page = 0.8 * _scrolled(tester).viewportDimension;
        await _press(tester, LogicalKeyboardKey.pageDown);
        expect(_scrolled(tester).pixels, moreOrLessEquals(page));
        await _press(tester, LogicalKeyboardKey.pageDown);
        expect(_scrolled(tester).pixels, moreOrLessEquals(2 * page));
        await _press(tester, LogicalKeyboardKey.pageUp);
        await _press(tester, LogicalKeyboardKey.pageUp);
        expect(_scrolled(tester).pixels, 0);
      }

      await pages();
      await _edit(tester);
      final caret = _box(tester).selection;
      await pages();
      expect(_box(tester).selection, caret);
    }, variant: TargetPlatformVariant.all());
  });

  _onTheFake();
}

/// The web's scenes of an edit, on the fake over the real core.
void _onTheFake() {
  const notes = "notes/call-notes.txt";
  const changed = "call-notes.txt changed since you opened it";

  group("on the fake", () {
    testWidgets("an edit is saved, and its folder lists the new size", (
      tester,
    ) async {
      final f = await _fake(tester, "connections_none", notes);
      await _edit(tester);
      await _replace(tester, "Call Ada\nThen Bob");
      await tester.tap(_save);
      await tester.pump();
      expect(_word(tester), "Saving");
      await f.ended();
      expect(f.text, "Call Ada\nThen Bob\n");
      expect(_box(tester).text, "Call Ada\nThen Bob");

      await tester.tap(find.widgetWithText(TextButton, "notes"));
      await tester.pump();
      await f.waits(
        () => find
            .descendant(
              of: find.widgetWithText(ListTile, "call-notes.txt"),
              matching: find.text("18 B"),
            )
            .evaluate()
            .isNotEmpty,
        "the new size",
      );
    });

    /// The whole app in a window of `window`, with [notes] open and an "x"
    /// typed into it. With the text in its box.
    Future<(_Fake, String)> typedIn(WidgetTester tester, Size window) async {
      final f = await _fake(
        tester,
        "connections_none",
        notes,
        window: window,
        inApp: true,
      );
      await _edit(tester);
      await _type(tester, "x");
      final typed = _box(tester).text;
      expect(typed, startsWith("x"));
      return (f, typed);
    }

    /// Chooses File > Files…, which opens nothing and asks nothing.
    Future<void> opensNothing(WidgetTester tester, _Fake f) async {
      _menu(tester, "Files…");
      await _pass(tester);
      expect(_pages, findsOneWidget);
      expect(find.byType(AlertDialog), findsNothing);
      expect(editsOf(f.store).atStake, isTrue);
    }

    /// The edit goes on, with `typed` in its box.
    void goesOn(WidgetTester tester, String typed) {
      expect(_editing(tester), isTrue);
      expect(_box(tester).text, typed);
      expect(_word(tester), "Save");
    }

    testWidgets("File > Files… from a chat over an edit with changes leaves "
        "the edit as it is", (tester) async {
      final (f, typed) = await typedIn(tester, _phone);
      // A new chat comes over the edit, whose page stays beneath.
      _menu(tester, "New Chat");
      await f.waits(
        () => find.byType(FilesPage).evaluate().isEmpty,
        "the chat over Files",
      );
      await opensNothing(tester, f);
      await tester.binding.handlePopRoute();
      await f.shown(find.byType(FileText));
      await _pass(tester);
      goesOn(tester, typed);
    }, variant: desktop);

    for (final (where, window) in _layouts) {
      testWidgets("File > Files… leaves an edit with changes as it is, "
          "$where", (tester) async {
        final (f, typed) = await typedIn(tester, window);
        await opensNothing(tester, f);
        goesOn(tester, typed);
      }, variant: desktop);

      testWidgets("File > Files… opens Files over an edit with no changes, "
          "and with no edit, $where", (tester) async {
        final f = await _fake(
          tester,
          "connections_none",
          notes,
          window: window,
          inApp: true,
        );
        await _edit(tester);
        _menu(tester, "Files…");
        await _pass(tester);
        expect(find.byType(AlertDialog), findsNothing);
        expect(editsOf(f.store).editing, isFalse);
        expect(_pages, findsNWidgets(2));

        _menu(tester, "Files…");
        await _pass(tester);
        expect(_pages, findsNWidgets(3));
      }, variant: desktop);
    }

    testWidgets("Windows' line ends stay", (tester) async {
      final f = await _fake(tester, "connections_none", "notes/windows.txt");
      final was = f.text!;
      expect(was, contains("\r\n"));
      await _edit(tester);
      await _replace(tester, "Hello\n${_box(tester).text}");
      await tester.tap(_save);
      await f.ended();
      expect(f.text, "Hello\r\n$was");
    });

    testWidgets("a save that fails says why, each time", (tester) async {
      final f = await _fake(
        tester,
        "connections_none",
        "notes/locked/rates.txt",
      );
      await _edit(tester);
      await _replace(tester, "Free");
      final why = find.text(
        "This computer doesn't give lexe.bot permission to change this folder.",
      );
      for (var i = 0; i < 2; i++) {
        await tester.tap(_save);
        await tester.pump();
        expect(_word(tester), "Saving");
        await f.waits(
          () => why.evaluate().isNotEmpty && _word(tester) == "Save",
          "why",
        );
        expect(_editing(tester), isTrue);
        expect(_box(tester).text, "Free");
        await _sayingGone(tester);
        expect(why, findsNothing);
      }
      expect(f.text, isNot("Free\n"));
    });

    testWidgets("a text too long to edit offers no Edit", (tester) async {
      final f = await _fake(tester, "connections_none", "notes/requests.txt");
      expect(f.file?.editable, isTrue);
      expect(_button("Download"), findsOneWidget);
      expect(_button("Edit"), findsNothing);
    });

    testWidgets("markdown and a CSV are edited as their source", (
      tester,
    ) async {
      for (final path in ["companies/acme/brief.md", "data.csv"]) {
        final f = await _fake(tester, "connections_none", path);
        expect(find.byType(FileText), findsNothing);
        await _edit(tester);
        expect("${_box(tester).text}\n", f.text);
        await _tap(tester, "Cancel");
        expect(find.byType(FileText), findsNothing);
      }
    });

    testWidgets("a file that changed is asked about before it is replaced", (
      tester,
    ) async {
      final f = await _fake(tester, "files_change", notes);
      await _edit(tester);
      await _replace(tester, "Mine");
      await f.shown(find.text("This file has changed."));
      await tester.tap(_save);
      await f.shown(find.text(changed));
      await _tap(tester, "Keep editing");
      expect(_editing(tester), isTrue);
      expect(_box(tester).text, "Mine");

      await tester.tap(_save);
      await f.shown(find.text("Replace file"));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text("Replace file"));
      await f.ended();
      expect(f.text, "Mine\n");
      expect(_box(tester).text, "Mine");
    });

    testWidgets("a file that changed shows once the changes are discarded", (
      tester,
    ) async {
      final f = await _fake(tester, "files_change", notes);
      await _edit(tester);
      await _replace(tester, "Mine");
      await f.waits(() => f.file?.newer == Newer.changed, "the change");
      await tester.tap(_save);
      await f.shown(find.text(changed));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text("Discard changes"));
      await f.ended();
      await f.shown(find.textContaining("Added after you opened this file."));
      expect(_box(tester).text, isNot(contains("Mine")));
    });

    testWidgets("a file that is gone is saved as a new one", (tester) async {
      final f = await _fake(tester, "files_change", "data.csv");
      await _edit(tester);
      await _replace(tester, "a,b\n1,2");
      await f.shown(find.text("This file no longer exists."));
      await tester.tap(_save);
      await f.shown(find.text("data.csv no longer exists"));
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text("Save as new file"));
      await f.ended();
      expect(f.text, "a,b\n1,2\n");
      expect(f.file?.newer, isNull);
      expect(find.byType(Table), findsOneWidget);
    });

    testWidgets("a save wakes a home that fell asleep during the edit", (
      tester,
    ) async {
      final f = await _fake(tester, "files_fall_asleep", notes);
      await _edit(tester);
      await _replace(tester, "Call Ada");
      await f.shown(find.textContaining("Cloud is asleep."));
      expect(_editing(tester), isTrue);
      expect(_box(tester).text, "Call Ada");

      await tester.tap(_save);
      await f.waits(() => _word(tester) == "Waking", "Waking");
      await f.ended();
      expect(f.text, "Call Ada\n");
      await f.waits(
        () => find.textContaining("Cloud is").evaluate().isEmpty,
        "the bar to go",
      );
    });

    testWidgets("Edit is offered in a folder shared to change, and not in one "
        "shared to read", (tester) async {
      final f = await _fake(
        tester,
        "sandbox_in_force",
        "~/lexebot/todo.md",
        on: "Work laptop",
      );
      await f.shown(_button("Edit"));

      final terms = await _fake(
        tester,
        "sandbox_in_force",
        "~/Documents/terms.txt",
        on: "Work laptop",
      );
      await terms.waits(
        () => switch (terms.home?.files.folder?.state) {
          ListedFolderState(:final readOnly) => readOnly,
          _ => false,
        },
        "its folder",
      );
      expect(_button("Download"), findsOneWidget);
      expect(_button("Edit"), findsNothing);
    });
  });
}

/// Lines of a file longer than any window here.
final String _long = [for (var i = 0; i < 400; i++) "line $i\n"].join();

/// The Files page over a made-up store, and what "Cloud" says of its file.
class _Files {
  /// What was asked where a download goes, and says nowhere.
  final TestSaver saver = TestSaver(chooses: false);
  late final TestStore t = TestStore(saver: this.saver)..signIn();

  /// The saves asked for, in order.
  List<SaveFileIntent> get saves =>
      this.t.dispatched.whereType<SaveFileIntent>().toList();

  /// How many times the file was asked for.
  int get reads => this.t.dispatched.whereType<ReadFileIntent>().length;

  /// Whether the file at `path` was asked for.
  bool asked(String path) =>
      this.t.dispatched.contains(ReadFileIntent(home: "cloud", path: path));

  /// "Cloud", in the state `home`, has the file at `path` as said: `text`,
  /// unless `state` is given.
  void shows(
    String text, {
    String path = _path,
    String? version = "v1",
    bool editable = true,
    int? size,
    List<MdBlock>? markdown,
    FileState? state,
    FileSaveState? save,
    Newer? newer,
    CopyView? copy,
    HomeState home = _online,
  }) {
    final file = FileView(
      path: path,
      askedPath: path,
      name: path.split("/").last,
      state:
          state ??
          TextFileState(
            text: text,
            size: size ?? text.length,
            markdown: markdown,
          ),
      version: version,
      editable: editable,
      save: save,
      newer: newer,
      copy: copy,
    );
    this.t.apply(HomesUpdate(homes: [this._cloud(home, file), homes.last]));
  }

  /// The files in its folder but "b.txt" and the one shown.
  List<String> others = const [];

  HomeView _cloud(HomeState state, FileView? file) => cloudWith(
    HomeFilesView(
      changesFiles: true,
      hasTrash: false,
      folder: FolderView(
        path: "notes",
        state: ListedFolderState(
          entries: [
            for (final name in ["b.txt", ...this.others])
              FileEntryView(
                name: name,
                kind: FileKind.file,
                size: 10,
                hidden: false,
                kept: false,
              ),
          ],
          more: false,
          readOnly: false,
        ),
        trashes: false,
      ),
      file: file,
    ),
    state: state,
  );
}

/// Shows the app in a window of `window`, and opens `store`'s Files at the
/// file `path` on `home`, as a link does: over the whole app if `inApp`, else
/// over a page that has the link alone.
Future<void> _show(
  WidgetTester tester,
  ClientStore store, {
  required String home,
  required String path,
  Size window = _phone,
  bool inApp = false,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  // A page shown before closes its file as it goes.
  await tester.pumpWidget(const SizedBox.shrink());
  if (inApp) {
    await tester.pumpWidget(LexeBotApp(store: store));
    await tester.pump();
    final shell = tester.element(find.byType(HomeShell));
    unawaited(openFilesPage(shell, store, home: home, file: path));
    return _pass(tester);
  }
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () =>
                openFilesPage(context, store, home: home, file: path),
            child: const Text("Open Files"),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open Files"));
  await _pass(tester);
}

/// Every Files page open, those under another page too.
final Finder _pages = find.byType(FilesPage, skipOffstage: false);

/// Opens Files at [_other], as a link in a page over the open Files does.
void _link(WidgetTester tester, ClientStore store) {
  final under = tester.element(find.text("Open Files", skipOffstage: false));
  unawaited(openFilesPage(under, store, home: "cloud", file: _other));
}

/// Chooses `label` in the Mac's menu bar, which is live over every page.
void _menu(WidgetTester tester, String label) {
  final bar = tester.widget<PlatformMenuBar>(
    find.byType(PlatformMenuBar, skipOffstage: false),
  );
  Iterable<PlatformMenuItem> items(PlatformMenuItem item) => switch (item) {
    PlatformMenu(:final menus) => menus.expand(items),
    PlatformMenuItemGroup(:final members) => members.expand(items),
    _ => [item],
  };
  bar.menus.expand(items).firstWhere((i) => i.label == label).onSelected!();
}

/// The system asks the app to quit: what the app answers, before anything it
/// may ask has been answered.
Future<Object?> systemQuits(WidgetTester tester) async {
  const platform = SystemChannels.platform;
  ByteData? reply;
  unawaited(
    tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      platform.name,
      platform.codec.encodeMethodCall(
        const MethodCall("System.requestAppExit"),
      ),
      (data) => reply = data,
    ),
  );
  await tester.pump();
  expect(reply, isNotNull, reason: "the app answers at once");
  final answer = platform.codec.decodeEnvelope(reply!) as Map<String, Object?>;
  return answer["response"];
}

/// The Mac's window, as `MainFlutterWindow.swift` has it: the calls it got.
List<String> macWindow(WidgetTester tester) {
  const channel = MethodChannel("lexe.bot/window");
  final calls = <String>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(channel, (call) async {
    calls.add(call.method);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  return calls;
}

/// Opens "Cloud"'s file at `path`, which holds `text`.
Future<_Files> _open(
  WidgetTester tester,
  String text, {
  String path = _path,
  int? size,
  List<MdBlock>? markdown,
  Size window = _phone,
  bool inApp = false,
}) async {
  final files = _Files();
  await _show(
    tester,
    files.t.store,
    home: "cloud",
    path: path,
    window: window,
    inApp: inApp,
  );
  files.shows(text, path: path, size: size, markdown: markdown);
  await tester.pumpAndSettle();
  return files;
}

/// Lets a page or dialog come or go, past any spinner, which never settles.
Future<void> _pass(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

/// The button that shows as `label`, and takes presses: not one that keeps
/// its room unseen.
Finder _button(String label) => _whole(label).hitTestable();

/// The button labelled `label`, though it is unseen or takes no press.
Finder _whole(String label) => find.ancestor(
  of: find.text(label),
  matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
);

final Finder _save = find.byType(FilledButton);

/// The word on Save.
String _word(WidgetTester tester) {
  final words = tester.widget<IndexedStack>(
    find.descendant(of: _save, matching: find.byType(IndexedStack)),
  );
  return ["Save", "Saving", "Waking"][words.index!];
}

EditableTextState _field(WidgetTester tester) => tester.state(
  find.descendant(
    of: find.byType(FileText),
    matching: find.byType(EditableText),
  ),
);

RenderEditable _text(WidgetTester tester) => _field(tester).renderEditable;

TextEditingController _box(WidgetTester tester) =>
    _field(tester).widget.controller;

bool _editing(WidgetTester tester) => !_field(tester).widget.readOnly;

/// Presses `label`, once the head takes presses, and lets what comes settle.
Future<void> _tap(WidgetTester tester, String label) async {
  await tester.pump(const Duration(milliseconds: 300));
  await tester.tap(
    label == "Save" ? _save : find.text(label).hitTestable().last,
  );
  await _pass(tester);
}

/// Presses Edit, and lets the text take the focus.
Future<void> _edit(WidgetTester tester) async {
  await _tap(tester, "Edit");
  expect(_editing(tester), isTrue);
}

/// Lets the bar that says something go in its time.
Future<void> _sayingGone(WidgetTester tester) async {
  // It comes, stays for four seconds, and goes.
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(seconds: 1));
  }
  expect(find.byType(SnackBar), findsNothing);
}

/// Types `typed` at the caret, as a keyboard does.
Future<void> _type(WidgetTester tester, String typed) async {
  final value = _box(tester).value;
  final at = value.selection;
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: value.text.replaceRange(at.start, at.end, typed),
      selection: TextSelection.collapsed(offset: at.start + typed.length),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 200));
}

/// Types `text` over all of the text.
Future<void> _replace(WidgetTester tester, String text) async {
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

Future<void> _press(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  bool meta = false,
}) async {
  if (meta) await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  await tester.sendKeyEvent(key);
  if (meta) await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await _pass(tester);
}

/// Whether the button `label` has the focus.
bool _focused(String label) =>
    Focus.of(find.text(label).evaluate().single).hasPrimaryFocus;

ScrollPosition _scrolled(WidgetTester tester) => tester
    .state<ScrollableState>(
      find
          .descendant(
            of: find.byType(CustomScrollView),
            matching: find.byType(Scrollable),
          )
          .first,
    )
    .position;

double _headBottom(WidgetTester tester) => tester
    .getRect(
      find.ancestor(of: _save, matching: find.byType(TextFieldTapRegion)).first,
    )
    .bottom;

/// Where on the screen the caret's line at `offset` starts.
double _lineTop(WidgetTester tester, int offset) {
  final text = _text(tester);
  final caret = text.getLocalRectForCaret(TextPosition(offset: offset));
  final middle = text.localToGlobal(caret.center).dy;
  return middle - text.preferredLineHeight / 2;
}

/// How far the page is scrolled, where the text's box is on the screen, and
/// where each of its lines starts.
({double scrolled, Offset box, List<Offset> lines}) _placesNow(
  WidgetTester tester,
) {
  final text = _text(tester);
  final lines = <Offset>[];
  var at = 0;
  for (final line in _box(tester).text.split("\n")) {
    final caret = text.getLocalRectForCaret(TextPosition(offset: at));
    lines.add(text.localToGlobal(caret.topLeft));
    at += line.length + 1;
  }
  return (
    scrolled: _scrolled(tester).pixels,
    box: tester.getTopLeft(find.byType(FileText)),
    lines: lines,
  );
}

/// [_placesNow] as text, to compare.
String _places(WidgetTester tester) => "${_placesNow(tester)}";

/// The Files page on the fake.
class _Fake {
  _Fake(this.tester, this.store, this.homeName);

  final WidgetTester tester;
  final ClientStore store;
  final String? homeName;

  HomeView? get home => this.store.homes.value
      .where(
        (home) => this.homeName == null
            ? home.kind == HomeKind.cloud
            : home.name == this.homeName,
      )
      .firstOrNull;

  FileView? get file => this.home?.files.file;

  /// The file's text, as the core shows it.
  String? get text => switch (this.file?.state) {
    TextFileState(:final text) => text,
    _ => null,
  };

  /// Draws until `done` holds, for 30 seconds at most, with the test's clock
  /// going as the fake's does.
  Future<void> waits(bool Function() done, String what) async {
    final end = DateTime.now().add(const Duration(seconds: 30));
    while (!done()) {
      if (DateTime.now().isAfter(end)) fail("Timed out waiting for $what");
      const step = Duration(milliseconds: 5);
      await this.tester.runAsync(() => Future<void>.delayed(step));
      await this.tester.pump(step);
    }
  }

  Future<void> shown(Finder finder) =>
      this.waits(() => finder.evaluate().isNotEmpty, "$finder");

  /// Waits until the edit has ended, and the file shows to read.
  Future<void> ended() => this.waits(
    () => _button("Edit").evaluate().isNotEmpty && this.text != null,
    "the edit's end",
  );
}

/// Opens the file `path` on the fake in `scenario`, once its text and folder
/// show: "Cloud"'s, or of the home named `on`.
Future<_Fake> _fake(
  WidgetTester tester,
  String scenario,
  String path, {
  String? on,
  Size window = _phone,
  bool inApp = false,
}) async {
  final store = (await tester.runAsync(() async {
    final store = startFake(scenario);
    await until(() => store.homes.value.isNotEmpty && store.readCredit != null);
    return store;
  }))!;
  final fake = _Fake(tester, store, on);
  await fake.waits(() => fake.home?.state is OnlineHomeState, "the home");
  await _show(
    tester,
    store,
    home: fake.home!.id,
    path: path,
    window: window,
    inApp: inApp,
  );
  await fake.waits(
    () =>
        fake.text != null &&
        fake.home?.files.folder?.state is ListedFolderState,
    "the file",
  );
  await tester.pump();
  return fake;
}
