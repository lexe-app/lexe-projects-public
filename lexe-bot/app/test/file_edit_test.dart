// The Files page's edit of a file's text, on made-up views: the text between
// the file and its box, each end of a save, the write that replaces a file
// that changed, and an edit that outlives whatever comes of its file.

import 'dart:async' show Completer;
import 'dart:convert' show utf8;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show FailedCallException, FileWritten;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChangedFileSaveState,
        ComputerView,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        FailedFileSaveState,
        FailedFileState,
        FileSaveState,
        FileState,
        FileView,
        HomeFilesView,
        HomeState,
        HomeView,
        HomesUpdate,
        Intent,
        LoadingFileState,
        Newer,
        OfflineHomeState,
        OnlineHomeState,
        SaveFileIntent,
        SavingFileSaveState,
        TextFileState;
import 'package:flutter/widgets.dart'
    show TextEditingController, TextEditingValue, TextSelection;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/file_edit.dart'
    show
        ChangedAnswer,
        FileEdit,
        FileEditHost,
        editsOf,
        mended,
        plainEnds,
        toBox,
        toFile,
        windowsEnds;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/transfers.dart' show FileCalls;

import 'fixtures.dart' show cloudWith;

const _asked = "notes/a.txt";
const _path = "/home/notes/a.txt";
const _mark = "\u{feff}";

const _saving = SavingFileSaveState(waking: false);
const _changed = ChangedFileSaveState();
const _why = "The connection to this computer broke.";
const _failed = FailedFileSaveState(why: _why);

/// What the core says of a save that it refuses.
const _refusal = "This text is too long to save.";

const _online = OnlineHomeState(computer: ComputerView.ready);

void main() {
  group("Windows' line ends", () {
    test("are a text's only if all of its line ends are", () {
      for (final text in ["a\r\nb", "\r\n", "\r\n\r\n", "${_mark}a\r\n"]) {
        expect(windowsEnds(text), isTrue, reason: "${text.codeUnits}");
      }
      for (final text in [
        "",
        "a",
        "\n",
        "a\nb",
        "\na\r\n",
        "a\r\nb\nc",
        "a\r\n\nb",
        // A lone `\r`.
        "a\r\nb\rc",
        "a\r\n\r",
        "\ra\r\n",
        "a\r\r\nb",
      ]) {
        expect(windowsEnds(text), isFalse, reason: "${text.codeUnits}");
      }
    });

    test("are plain ones in the box, and mixed ones stay", () {
      expect(toBox("a\r\nb"), "a\nb");
      expect(toBox("a\r\nb\nc"), "a\r\nb\nc");
      expect(toBox("a\r\nb\rc"), "a\r\nb\rc");
    });
  });

  group("the text in the box", () {
    test("has no byte-order mark", () {
      expect(toBox("${_mark}a"), "a");
      expect(toBox("${_mark}a\r\nb\r\n"), "a\nb");
      expect(toBox(_mark), "");
    });

    test("leaves out the last line end, and no more", () {
      expect(toBox(""), "");
      expect(toBox("a"), "a");
      expect(toBox("a\n"), "a");
      expect(toBox("a\n\n"), "a\n");
      expect(toBox("a\r\nb\r\n"), "a\nb");
      expect(toBox("\n"), "");
      expect(toBox("\r\n"), "");
    });

    test("gets back the last line end that its file had", () {
      expect(mended("a\nb", "a\n"), "a\nb\n");
      expect(mended("a\nb\n", "a\n"), "a\nb\n\n");
      expect(mended("", "a\r\n"), "\n");
      expect(mended("", "\n"), "\n");
    });

    test("gets no last line end where its file had none", () {
      expect(mended("a\nb", "a"), "a\nb");
      expect(mended("a\nb\n", "a"), "a\nb\n");
      expect(mended("", "a"), "");
      expect(mended("a", ""), "a");
    });
  });

  group("what comes into the box", () {
    TextEditingValue value(String text, int caret) => TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
    );

    test("ends its lines plainly, however a paste ends them", () {
      // "x\r\ny\rz" pasted after "a", which leaves the caret after it.
      final now = value("ax\r\ny\rz\nb", 7);
      expect(plainEnds(value("a\nb", 1), now), value("ax\ny\nz\nb", 6));

      const all = TextEditingValue(
        text: "\r\na\r\n",
        selection: TextSelection(baseOffset: 5, extentOffset: 0),
      );
      const plain = TextEditingValue(
        text: "\na\n",
        selection: TextSelection(baseOffset: 3, extentOffset: 0),
      );
      expect(plainEnds(TextEditingValue.empty, all), plain);
    });

    test("is left as it is with no such end, or in a text that shows one", () {
      final typed = value("a\nxb", 3);
      expect(plainEnds(value("a\nb", 2), typed), same(typed));
      final mixed = value("a\r\nx\r\nb\nc", 6);
      expect(plainEnds(value("a\r\nb\nc", 3), mixed), same(mixed));
    });
  });

  // The cases of the core's own test of its save, in `files/saves.rs`.
  test("a file is written with the line ends and the mark it had", () {
    for (final (was, text, whole) in [
      // Every line of the file's ends in CRLF.
      ("a\r\nb\r\n", "a\nc\nb\n", "a\r\nc\r\nb\r\n"),
      ("a\r\nb", "a\r\nc\nd\re", "a\r\nc\r\nd\r\ne"),
      // Mixed, line feeds alone, or none.
      ("a\r\nb\nc", "a\nb\r\nd", "a\nb\r\nd"),
      ("a\r\nb\rc", "a\nd", "a\nd"),
      ("a\nb", "a\nc\n", "a\nc\n"),
      ("a", "a\nb\r\n", "a\nb\r\n"),
      ("", "a\n", "a\n"),
      ("\r\n", "a\n", "a\r\n"),
      // The byte-order mark, dropped and kept.
      ("${_mark}a\n", "b\n", "${_mark}b\n"),
      ("${_mark}a\n", "${_mark}b\n", "${_mark}b\n"),
      ("${_mark}a\r\n", "b\nc", "${_mark}b\r\nc"),
      ("${_mark}a", "", _mark),
      ("a", "b", "b"),
    ]) {
      expect(toFile(text, was), whole, reason: "over ${was.codeUnits}");
    }
  });

  group("Edit", () {
    _test("needs a text and its version", (t) async {
      for (final file in [
        _file("one", version: null),
        _file("", state: const LoadingFileState()),
        _file("", state: const FailedFileState(why: _why)),
      ]) {
        t.shows(file);
        t.start(file);
        expect(t.edit.editing, isFalse);
      }
      t.open("one");
      expect(t.edit.editing, isTrue);
      expect(t.edit.takes, isTrue);
      expect((t.edit.name, t.edit.home, t.edit.size), ("a.txt", "cloud", 3));
    });

    _test("puts the text in a new box, with what was selected", (t) async {
      final read = t.edit.box;
      const selection = TextSelection(baseOffset: 0, extentOffset: 3);
      t.edit.show("one\r\ntwo\r\n");
      read.selection = selection;
      t.open("one\r\ntwo\r\n");
      expect(t.edit.box, isNot(same(read)));
      expect(t.edit.box.text, "one\ntwo");
      expect(t.edit.box.selection, selection);
    });

    _test("selects nothing in a text that isn't the one read", (t) async {
      t.edit.show("one");
      t.edit.box.selection = const TextSelection.collapsed(offset: 2);
      t.open("two");
      expect(t.edit.box.selection.isValid, isFalse);
    });

    _test("while one is under way changes nothing", (t) async {
      t.editTo("one", "two");
      final box = t.edit.box;
      t.start(_file("three", version: "v2"));
      expect(t.edit.box, same(box));
      expect(box.text, "two");
      expect(t.edit.unsaved, isTrue);
    });

    _test("has changes only while the text isn't as it was", (t) async {
      t.open("one\n");
      expect(t.edit.unsaved, isFalse);
      t.type("one!");
      expect(t.edit.unsaved, isTrue);
      t.type("one");
      expect(t.edit.unsaved, isFalse);
    });
  });

  group("a save", () {
    _test("sends the box's text mended, and the version at Edit", (t) async {
      t.open("one\r\n");
      t.type("one\ntwo");
      // A version that shows since isn't the one the edit began from.
      t.shows(_file("theirs", version: "v2", newer: Newer.changed));
      t.edit.save();
      expect(t.sent, [_intent("one\ntwo\n")]);
      expect((t.edit.saving, t.edit.busy, t.edit.takes), (true, true, false));
    });

    _test("isn't sent with no changes, or while one is under way", (t) async {
      t.edit.save();
      t.open("one");
      t.edit.save();
      expect(t.sent, isEmpty);

      t.type("two");
      t.edit.save();
      t.edit.save();
      t.shows(_file("one", save: _saving));
      t.edit.save();
      expect(t.sent, hasLength(1));
    });

    _test("isn't sent while one from before the edit goes", (t) async {
      t.shows(_file("one", save: _saving));
      t.start(_file("one", save: _saving));
      t.type("two");
      expect((t.edit.busy, t.edit.saving, t.edit.takes), (true, false, false));
      t.edit.save();
      expect(t.sent, isEmpty);

      // How that one ends isn't this edit's to say.
      t.shows(_file("one", save: _failed));
      expect(t.edit.busy, isFalse);
      expect(t.said, isEmpty);
      t.edit.save();
      expect(t.sent, hasLength(1));
      t.shows(_file("one", save: _saving));
      t.shows(_file("two", version: "v2"));
      expect(t.edit.editing, isFalse);
    });

    _test("says while it waits for its home to wake", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      expect(t.edit.waking, isFalse);
      const waking = SavingFileSaveState(waking: true);
      t.shows(_file("one", save: waking), state: const AsleepHomeState());
      expect(t.edit.waking, isTrue);
      t.shows(_file("one", save: _saving));
      expect(t.edit.waking, isFalse);
      expect(t.edit.saving, isTrue);
    });
  });

  group("a save's end:", () {
    _test("it lands, which ends the edit", (t) async {
      t.editTo("one\n", "two");
      final box = t.edit.box;
      t.edit.save();
      t.shows(_file("one\n", save: _saving));
      expect(t.log, isEmpty);
      t.shows(_file("two\n", version: "v2"));
      expect(t.log, ["list", "saved"]);
      expect((t.edit.editing, t.edit.busy), (false, false));
      expect(t.edit.unsaved, isFalse);
      expect(t.edit.box, isNot(same(box)));
      expect(t.edit.box.text, "two");

      t.shows(_file("two\n", version: "v2", newer: Newer.changed));
      expect(t.log, hasLength(2));
    });

    _test("it lands on a file known to be newer, and asks nothing", (t) async {
      t.editTo("one", "two");
      t.shows(_file("one", newer: Newer.changed));
      t.edit.save();
      t.shows(_file("one", newer: Newer.changed, save: _saving));
      t.shows(_file("two", version: "v2"));
      expect(t.asked, isEmpty);
      expect(t.log, ["list", "saved"]);
    });

    _test("it fails, and the edit goes on", (t) async {
      await t.failed();
      expect(t.said, [_why]);
      expect(t.log, isEmpty);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
      expect(t.edit.box.text, "two");
      // Once for each save.
      t.shows(_file("one", save: _failed, newer: Newer.changed));
      expect(t.said, hasLength(1));
    });

    _test("it fails again in the same way, with no update to tell", (t) async {
      await t.failed();
      t.edit.save();
      // An update of something else is no sign of it.
      t.shows(_file("one", save: _failed, newer: Newer.changed));
      await t.pump(FileEdit.unansweredAfter - const Duration(milliseconds: 1));
      expect(t.edit.saving, isTrue);
      expect(t.said, hasLength(1));

      await t.pump(const Duration(milliseconds: 1));
      expect(t.said, [_why, _why]);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
    });

    _test("it lands after one that failed, however long it takes", (t) async {
      await t.failed();
      t.edit.save();
      t.shows(_file("one", save: _saving));
      await t.pump(FileEdit.unansweredAfter * 2);
      expect(t.edit.saving, isTrue);
      expect(t.said, hasLength(1));
      t.shows(_file("two", version: "v2"));
      expect(t.log, ["list", "saved"]);
    });

    _test("it fails at once, in another way than the last", (t) async {
      await t.failed();
      t.edit.save();
      const why = "This computer isn't online.";
      t.shows(_file("one", save: const FailedFileSaveState(why: why)));
      expect(t.said, [_why, why]);
      expect(t.edit.takes, isTrue);
      await t.pump(FileEdit.unansweredAfter);
      expect(t.said, hasLength(2));
    });

    _test("the core refuses it, and the edit goes on", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      await t.refuses();
      expect((t.edit.takes, t.edit.unsaved), (true, true));
      // Said once, where the edit is, and not by the app too.
      expect(t.said, [_refusal]);
      expect(t.errors, isEmpty);
      expect(t.log, isEmpty);
      t.edit.save();
      expect(t.sent, hasLength(2));
    });

    _test("the core refuses it after one that failed", (t) async {
      await t.failed();
      t.edit.save();
      await t.refuses();
      expect(t.edit.takes, isTrue);
      await t.pump(FileEdit.unansweredAfter);
      expect(t.said, [_why, _refusal]);
      expect(t.errors, isEmpty);
    });

    _test("an error with no save waiting for its first word is the app's to "
        "say", (t) async {
      Future<void> tells(int errors, String when) async {
        await t.refuses();
        expect(t.errors, hasLength(errors), reason: when);
        expect(t.said, isEmpty, reason: when);
      }

      await tells(1, "before Edit");
      t.editTo("one", "two");
      await tells(2, "before a save");
      t.edit.save();
      t.shows(_file("one", save: _saving));
      await tells(3, "once the save shows under way");
      t.shows(_file("two", version: "v2"));
      await tells(4, "after the edit");
    });

    _test("an error of something else isn't its end, as it then shows", (
      t,
    ) async {
      t.editTo("one", "two");
      t.edit.save();
      await t.refuses();
      expect(t.edit.saving, isFalse);
      t.shows(_file("one", save: _saving));
      expect((t.edit.saving, t.edit.takes), (true, false));
      t.shows(_file("two", version: "v2"));
      expect(t.log, ["list", "saved"]);
      expect(t.edit.editing, isFalse);
    });

    _test("it shows under way late after one that failed, and lands", (
      t,
    ) async {
      await t.failed();
      t.edit.save();
      await t.pump(FileEdit.unansweredAfter);
      expect(t.said, [_why, _why]);
      t.shows(_file("one", save: _saving));
      expect(t.edit.saving, isTrue);
      t.shows(_file("one", save: _failed));
      expect(t.said, [_why, _why, _why]);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
    });

    _test("an error while it shows under way isn't its end", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      t.shows(_file("one", save: _saving));
      await t.refuses();
      expect(t.edit.saving, isTrue);
      expect(t.said, isEmpty);
      t.shows(_file("two", version: "v2"));
      expect(t.log, ["list", "saved"]);
    });

    _test("the file changed, which it asks about once a save", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      t.shows(_file("one", save: _saving));
      t.shows(_file("one", save: _changed));
      expect(t.asked, [("a.txt", Newer.changed)]);
      expect(t.edit.saving, isFalse);
      t.shows(_file("one", save: _changed, newer: Newer.changed));
      expect(t.asked, hasLength(1));
      await t.answer(ChangedAnswer.keep);

      t.edit.save();
      t.shows(_file("one", save: _saving, newer: Newer.changed));
      t.shows(_file("one", save: _changed, newer: Newer.changed));
      expect(t.asked, hasLength(2));
      await t.answer(null);

      // Found so at once, as the last was.
      t.edit.save();
      await t.pump(FileEdit.unansweredAfter);
      expect(t.asked, hasLength(3));
      expect(t.said, isEmpty);
    });

    _test("the file is gone, as it asks", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      t.shows(_file("one", save: _changed, newer: Newer.gone));
      expect(t.asked, [("a.txt", Newer.gone)]);
    });

    _test("nothing comes of it, as the file leaves the view", (t) async {
      t.editTo("one", "two");
      t.edit.save();
      t.shows(_file("one", save: _saving));
      t.shows(null);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
      expect(t.edit.box.text, "two");
      expect(t.log, isEmpty);
      expect(t.said, isEmpty);
    });
  });

  group("a file that changed:", () {
    for (final answer in [ChangedAnswer.keep, null]) {
      _test("$answer keeps the edit as it is", (t) async {
        await t.found("one", "two");
        final box = t.edit.box;
        await t.answer(answer);
        expect(t.edit.box, same(box));
        expect(box.text, "two");
        expect((t.edit.takes, t.edit.unsaved), (true, true));
        expect(t.log, isEmpty);
        expect(t.calls.written, isEmpty);
      });
    }

    _test("show ends the edit, and reads the file", (t) async {
      await t.found("one", "two");
      await t.answer(ChangedAnswer.show);
      expect(t.edit.editing, isFalse);
      expect(t.edit.box.text, "one");
      expect(t.log, ["read"]);
      expect(t.calls.written, isEmpty);
    });

    _test("replace writes the text over it, then reads it", (t) async {
      final writes = t.calls.waits = Completer();
      await t.found("one\r\n", "one\ntwo", marked: true);
      final box = t.edit.box;
      await t.answer(ChangedAnswer.replace);
      final [write] = t.calls.written;
      expect((write.home, write.path), ("cloud", _path));
      expect((write.replace, write.last), (true, true));
      // The byte-order mark's three bytes, then Windows' line ends.
      const mark = [0xef, 0xbb, 0xbf];
      expect(write.data, [...mark, ...utf8.encode("one\r\ntwo\r\n")]);
      expect((t.edit.saving, t.edit.busy), (true, true));
      expect(t.log, isEmpty);

      writes.complete();
      await t.pump();
      expect(t.log, ["list", "read"]);
      expect((t.edit.saving, t.edit.busy), (false, true));
      expect(t.edit.unsaved, isFalse);
      expect(t.edit.size, 13);

      // Until the home answers, the file shows by the path as asked.
      t.shows(_loading);
      expect((t.edit.editing, t.edit.busy), (true, true));
      expect(t.edit.box, same(box));
      t.shows(_file("one\r\ntwo\r\n", version: "v3", marked: true));
      expect(t.log, ["list", "read", "saved"]);
      expect((t.edit.editing, t.edit.busy), (false, false));
      expect(t.edit.box.text, "one\ntwo");
    });

    _test("replace that fails says why, and the edit goes on", (t) async {
      t.calls.fails = true;
      await t.found("one", "two");
      await t.answer(ChangedAnswer.replace);
      expect(t.said, [_why]);
      expect(t.log, isEmpty);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
      expect(t.edit.box.text, "two");
    });

    _test("replace ends an edit that put a last line end", (t) async {
      await t.replaced("one", "two\n");
      expect(t.edit.unsaved, isFalse);
      t.shows(_loading);
      t.shows(_file("two\n", version: "v3"));
      expect(t.log, ["list", "read", "saved"]);
      expect(t.edit.editing, isFalse);
    });

    _test("the file as it was before the write isn't its read", (t) async {
      await t.replaced("one", "two");
      t.shows(_file("theirs", version: "v2"));
      expect((t.edit.editing, t.edit.busy), (true, true));
      t.shows(_file("two", version: "v3"));
      expect(t.log, ["list", "read", "saved"]);
    });

    _test("what another wrote since shows once it is read", (t) async {
      await t.replaced("one", "two");
      t.shows(_loading);
      t.shows(_file("theirs", version: "v4"));
      expect(t.log, ["list", "read", "saved"]);
      expect(t.edit.box.text, "theirs");
    });

    for (final (name, end) in _unread) {
      _test("replace ends the edit too if $name", (t) async {
        await t.replaced("one", "two");
        end(t);
        expect(t.log, ["list", "read", "saved"]);
        expect((t.edit.editing, t.edit.busy), (false, false));
      });
    }

    for (final (name, end) in <(String, void Function(_Edit))>[
      (
        "the home goes offline",
        (t) => t.shows(_file("one"), state: const OfflineHomeState()),
      ),
      ("the file leaves the view", (t) => t.shows(null)),
    ]) {
      _test("replace ends the edit if $name during the write", (t) async {
        final writes = t.calls.waits = Completer();
        await t.found("one", "two");
        await t.answer(ChangedAnswer.replace);
        end(t);
        expect((t.edit.editing, t.edit.busy), (true, true));
        // No update tells of it again.
        writes.complete();
        await t.pump();
        expect(t.log, ["list", "read", "saved"]);
        expect((t.edit.editing, t.edit.busy), (false, false));
      });
    }
  });

  group("once the edit has ended,", () {
    for (final answer in ChangedAnswer.values) {
      _test("the answer ${answer.name} does nothing", (t) async {
        await t.found("one", "two");
        t.edit.stop();
        // Nor to an edit begun since.
        t.start(_file("one"));
        t.type("three");
        await t.answer(answer);
        expect(t.edit.box.text, "three");
        expect((t.edit.takes, t.edit.unsaved), (true, true));
        expect(t.log, isEmpty);
        expect(t.calls.written, isEmpty);
      });
    }

    for (final fails in [false, true]) {
      _test("a write that ${fails ? "fails" : "is done"} does nothing", (
        t,
      ) async {
        t.calls.fails = fails;
        final writes = t.calls.waits = Completer();
        await t.found("one", "two");
        await t.answer(ChangedAnswer.replace);
        t.edit.stop();
        t.start(_file("one"));
        t.type("three");
        writes.complete();
        await t.pump();
        expect(t.edit.box.text, "three");
        expect((t.edit.takes, t.edit.unsaved), (true, true));
        expect(t.log, isEmpty);
        expect(t.said, isEmpty);
      });
    }
  });

  group("more typed while it saves", () {
    _test("is yet to save, from the file as it landed", (t) async {
      t.editTo("one more", "two");
      final box = t.edit.box;
      t.edit.save();
      t.shows(_file("one more", save: _saving));
      t.type("two and more");
      t.shows(_file("two", version: "v2"));
      expect(t.log, ["list"]);
      t.goesOn(box, "two and more", size: 3, base: "v2");
    });

    _test("follows a last line end as the edit put it", (t) async {
      t.editTo("one", "two\n");
      t.edit.save();
      t.shows(_file("one", save: _saving));
      t.type("two\nthree");
      t.shows(_file("two\n", version: "v2"));
      expect(t.edit.unsaved, isTrue);
      t.type("two\n");
      expect(t.edit.unsaved, isFalse);
      t.type("two\nthree");
      t.edit.save();
      expect(t.sent.last, _intent("two\nthree", base: "v2"));
    });

    /// An edit whose "two" was written over the file, with more typed since.
    Future<TextEditingController> writtenOver(_Edit t) async {
      final writes = t.calls.waits = Completer();
      await t.found("one more", "two");
      await t.answer(ChangedAnswer.replace);
      t.type("two and more");
      writes.complete();
      await t.pump();
      expect(t.log, ["list", "read"]);
      expect((t.edit.busy, t.edit.unsaved), (true, true));
      return t.edit.box;
    }

    _test("is yet to save once a file replaced is read", (t) async {
      final box = await writtenOver(t);
      t.shows(_loading);
      t.shows(_file("two", version: "v3"));
      expect(t.log, ["list", "read"]);
      t.goesOn(box, "two and more", size: 3, base: "v3");
    });

    for (final (name, end) in _unread) {
      _test("is yet to save over what was written, if $name", (t) async {
        final box = await writtenOver(t);
        end(t);
        expect(t.log, ["list", "read"]);
        // The version is of the edit, as none is known of what was written.
        t.goesOn(box, "two and more", size: 3, base: "v1");
      });
    }
  });

  _test("an edit outlives whatever comes of its file and home", (t) async {
    t.editTo("one", "two");
    final box = t.edit.box;
    final file = _file("one");
    for (final shows in <void Function()>[
      () => t.shows(_loading),
      () => t.shows(_file("", state: const FailedFileState(why: _why))),
      () => t.shows(_file("other", path: "/home/b.txt", asked: "b.txt")),
      () => t.shows(_file("theirs", version: "v2")),
      () => t.shows(_file("one", newer: Newer.gone)),
      () => t.shows(file, state: const AsleepHomeState()),
      () => t.shows(file, state: const OfflineHomeState()),
      () => t.shows(null),
      () => t.store.apply(const HomesUpdate(homes: [])),
    ]) {
      shows();
      expect(t.edit.box, same(box));
      expect(box.text, "two");
      expect((t.edit.takes, t.edit.unsaved), (true, true));
    }
    expect(t.edit.name, "a.txt");
    expect(t.log, isEmpty);

    t.shows(file);
    t.edit.save();
    expect(t.sent, [_intent("two")]);
  });

  _test("stop shows the file as the view has it, in a new box", (t) async {
    t.editTo("one", "two");
    final box = t.edit.box;
    t.shows(_file("theirs\n", version: "v2"));
    t.edit.stop();
    expect(t.edit.box, isNot(same(box)));
    expect(t.edit.box.text, "theirs");
    expect((t.edit.editing, t.edit.unsaved), (false, false));

    // Or as it was at Edit, where the view has none.
    t.editTo("one\r\ntwo\r\n", "three", marked: true);
    t.shows(null);
    t.edit.stop();
    expect(t.edit.box.text, "one\ntwo");
  });

  _test("show leaves an edit's box alone", (t) async {
    t.editTo("one", "two");
    t.edit.show("theirs");
    expect(t.edit.box.text, "two");

    t.edit.stop();
    t.edit.show("theirs\n");
    expect(t.edit.box.text, "theirs");
    // The same text moves no selection.
    const selection = TextSelection.collapsed(offset: 3);
    t.edit.box.selection = selection;
    t.edit.show("theirs\n");
    expect(t.edit.box.selection, selection);
  });

  group("a store's edits", () {
    _test("are none before Edit, and ask nobody", (t) async {
      final edits = editsOf(t.store);
      expect((edits.editing, edits.atStake), (false, false));
      expect(await edits.mayLeave(), isTrue);
      expect(t.leaves, 0);
    });

    _test("tell whether one is under way, and at stake, as that changes", (
      t,
    ) async {
      final edits = editsOf(t.store);
      (bool, bool)? told;
      edits.addListener(() => told = (edits.editing, edits.atStake));
      Future<void> tells(
        String when, {
        required bool editing,
        required bool atStake,
      }) async {
        await t.pump();
        final now = (editing, atStake);
        expect((edits.editing, edits.atStake), now, reason: when);
        expect(told, now, reason: when);
        told = null;
      }

      t.open("one");
      await tells("at Edit", editing: true, atStake: false);
      t.type("two");
      await tells("typed", editing: true, atStake: true);
      t.type("one");
      await tells("typed back", editing: true, atStake: false);

      t.type("two");
      t.edit.save();
      await tells("the save sent", editing: true, atStake: true);
      t.shows(_file("one", save: _saving));
      await tells("under way", editing: true, atStake: true);
      t.shows(_file("one", save: _failed));
      await tells("failed", editing: true, atStake: true);
      t.edit.save();
      t.shows(_file("one", save: _saving));
      t.shows(_file("two", version: "v2"));
      await tells("saved", editing: false, atStake: false);

      t.editTo("one", "two");
      t.edit.stop();
      await tells("stopped", editing: false, atStake: false);
      t.editTo("one", "two");
      t.dispose();
      await tells("disposed", editing: false, atStake: false);
    });

    _test("are at stake while one saves, though its text is as it was", (
      t,
    ) async {
      t.editTo("one", "two");
      t.edit.save();
      t.type("one");
      expect(t.edit.unsaved, isFalse);
      expect(editsOf(t.store).atStake, isTrue);
    });

    _test("are at stake while one's text replaces its file", (t) async {
      final writes = t.calls.waits = Completer();
      await t.found("one", "two");
      await t.answer(ChangedAnswer.replace);
      t.type("one");
      expect(t.edit.unsaved, isFalse);
      expect(editsOf(t.store).atStake, isTrue);
      writes.complete();
      await t.pump();
    });

    _test("may leave as the edit's own page answers", (t) async {
      final edits = editsOf(t.store);
      t.editTo("one", "two");
      t.lets = false;
      expect(await edits.mayLeave(), isFalse);
      expect(t.leaves, 1);
      expect((t.edit.takes, t.edit.unsaved), (true, true));
      expect(t.edit.box.text, "two");

      t.lets = true;
      expect(await edits.mayLeave(), isTrue);
      expect(t.leaves, 2);
      expect((t.edit.editing, edits.editing), (false, false));
    });
  });

  group("dispose", () {
    // A timer left would fail the test as it ends.
    _test("while it saves leaves no timer and no listener", (t) async {
      await t.failed();
      t.edit.save();
      t.dispose();
      t.shows(_file("two", version: "v2"));
      await t.refuses();
      expect(t.log, isEmpty);
      expect(t.said, [_why]);
      expect(t.errors, [_refusal]);
    });

    _test("while it asks or writes leaves the answer nothing", (t) async {
      final writes = t.calls.waits = Completer();
      await t.found("one", "two");
      await t.answer(ChangedAnswer.replace);
      t.dispose();
      writes.complete();
      await t.pump();
      expect(t.log, isEmpty);
    });
  });
}

/// How the read of a file replaced may end with no text of it.
final _unread = <(String, void Function(_Edit))>[
  (
    "the home goes offline before the read",
    (t) => t.shows(_file("one"), state: const OfflineHomeState()),
  ),
  (
    "the home goes offline during the read",
    (t) {
      t.shows(_loading);
      t.shows(_loading, state: const OfflineHomeState());
    },
  ),
  ("the file leaves the view", (t) => t.shows(null)),
  (
    "another file shows",
    (t) => t.shows(_file("two", version: "v9", asked: "notes/b.txt")),
  ),
  (
    "the read fails",
    (t) {
      t.shows(_loading);
      t.shows(_file("", state: const FailedFileState(why: _why)));
    },
  ),
];

/// Tests an edit, in a test's own time, and that nothing of it is left.
void _test(String name, Future<void> Function(_Edit t) body) {
  testWidgets(name, (tester) async {
    final t = _Edit(tester);
    await body(t);
    t.dispose();
    // ignore: invalid_use_of_protected_member
    expect(t.store.homes.hasListeners, isFalse);
    expect(editsOf(t.store).editing, isFalse);
  });
}

/// The file, whose text is `text`, as its home's view has it: at the version
/// that an edit begins from, unless `version` says another, and with none if
/// it shows as another `state`. Dart drops the byte-order mark of a `marked`
/// one, which its size counts.
FileView _file(
  String text, {
  String? version = "v1",
  FileSaveState? save,
  Newer? newer,
  FileState? state,
  String path = _path,
  String asked = _asked,
  bool marked = false,
}) => FileView(
  path: path,
  askedPath: asked,
  name: "a.txt",
  state:
      state ??
      TextFileState(
        size: utf8.encode(text).length + (marked ? 3 : 0),
        text: text,
      ),
  newer: newer,
  version: state == null ? version : null,
  editable: state == null,
  save: save,
);

/// The file as it is read again: by the path it was asked for by.
final _loading = _file("", state: const LoadingFileState(), path: _asked);

SaveFileIntent _intent(String text, {String base = "v1"}) =>
    SaveFileIntent(home: "cloud", path: _path, text: text, base: base);

/// "Cloud", which shows `file`.
HomeView _home(FileView? file, {HomeState state = _online}) => cloudWith(
  HomeFilesView(file: file, changesFiles: true, hasTrash: false),
  state: state,
);

/// An edit on a store of made-up views, and the page that shows it.
class _Edit implements FileEditHost {
  _Edit(this.tester) {
    this._told = this._shown;
    this.edit.addListener(() => this._told = this._shown);
    this.store.errors.listen((error) => this.errors.add(error.message));
  }

  final WidgetTester tester;
  final _Calls calls = _Calls();
  late final ClientStore store = ClientStore(
    dispatch: this.sent.add,
    fileCalls: this.calls,
  );
  late final FileEdit edit = FileEdit(store: this.store, host: this);

  /// What the core was sent, in order.
  final List<Intent> sent = [];

  /// What the page was asked to do or told, but for questions and failures.
  final List<String> log = [];
  final List<String> said = [];

  /// The errors that the app says itself.
  final List<String> errors = [];

  /// How many times the page was asked whether the edit may go, and what it
  /// answers.
  int leaves = 0;
  bool lets = true;
  final List<(String, Newer)> asked = [];
  Completer<ChangedAnswer?>? _question;
  bool _disposed = false;

  /// What a page shows of the edit, as it last heard that it changed.
  late Object _told;
  Object get _shown => (
    this.edit.box,
    this.edit.editing,
    this.edit.busy,
    this.edit.saving,
    this.edit.waking,
    this.edit.unsaved,
  );

  void dispose() {
    if (this._disposed) return;
    this._heard();
    this._disposed = true;
    this.edit.dispose();
  }

  /// Checks that the page heard of all that changed.
  void _heard() {
    if (!this._disposed) expect(this._told, this._shown);
  }

  /// The home's view has `file` now.
  void shows(FileView? file, {HomeState state = _online}) {
    this.store.apply(HomesUpdate(homes: [_home(file, state: state)]));
    this._heard();
  }

  void start(FileView file) {
    this.edit.start(_home(file), file, "a.txt");
    this._heard();
  }

  /// Shows a file of `text`, and presses Edit.
  void open(String text, {bool marked = false}) {
    final file = _file(text, marked: marked);
    this.shows(file);
    this.start(file);
  }

  void type(String text) {
    this.edit.box.text = text;
    this._heard();
  }

  void editTo(String text, String typed, {bool marked = false}) {
    this.open(text, marked: marked);
    this.type(typed);
  }

  Future<void> pump([Duration? duration]) async {
    await this.tester.pump(duration);
    this._heard();
  }

  /// An error comes from the core, as when it refuses a save.
  Future<void> refuses() {
    const error = ErrorView(kind: ErrorKind.other, message: _refusal);
    this.store.apply(const ErrorUpdate(error: error));
    return this.pump();
  }

  /// An edit of "one" to "two" whose save failed.
  Future<void> failed() async {
    this.editTo("one", "two");
    this.edit.save();
    this.shows(_file("one", save: _saving));
    this.shows(_file("one", save: _failed));
    await this.pump();
  }

  /// An edit of `text` to `typed` whose save found the file changed.
  Future<void> found(String text, String typed, {bool marked = false}) async {
    this.editTo(text, typed, marked: marked);
    this.edit.save();
    this.shows(_file(text, save: _saving, marked: marked));
    this.shows(_file(text, save: _changed, marked: marked));
    expect(this.asked, hasLength(1));
    await this.pump();
  }

  /// That edit, with its text written over the file, which isn't read yet.
  Future<void> replaced(String text, String typed) async {
    await this.found(text, typed);
    await this.answer(ChangedAnswer.replace);
    expect(this.log, ["list", "read"]);
    expect((this.edit.editing, this.edit.busy), (true, true));
  }

  Future<void> answer(ChangedAnswer? answer) {
    this._question!.complete(answer);
    return this.pump();
  }

  /// Expects that the edit goes on in `box` with `text`, from a file of
  /// `size` bytes, and that a save of it names `base`.
  void goesOn(
    TextEditingController box,
    String text, {
    required int size,
    required String base,
  }) {
    expect(this.edit.box, same(box));
    expect(box.text, text);
    expect((this.edit.takes, this.edit.unsaved), (true, true));
    expect(this.edit.size, size);
    this.sent.clear();
    this.edit.save();
    expect(this.sent, [_intent(text, base: base)]);
  }

  @override
  Future<ChangedAnswer?> askChanged(String name, Newer newer) {
    this.asked.add((name, newer));
    return (this._question = Completer()).future;
  }

  @override
  void say(String why) => this.said.add(why);

  @override
  void readFile() => this.log.add("read");

  @override
  void relist() => this.log.add("list");

  @override
  void saved() => this.log.add("saved");

  @override
  Future<bool> mayLeave() async {
    this.leaves++;
    if (this.lets) this.edit.stop();
    return this.lets;
  }
}

typedef _Write = ({
  String home,
  String path,
  List<int> data,
  bool last,
  bool replace,
});

/// Calls that record each write, and answer it once [waits] is done, if set.
class _Calls implements FileCalls {
  final List<_Write> written = [];
  Completer<void>? waits;
  bool fails = false;

  @override
  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  }) async {
    this.written.add((
      home: home,
      path: path,
      data: data,
      last: last,
      replace: replace,
    ));
    await this.waits?.future;
    if (this.fails) {
      const error = ErrorView(kind: ErrorKind.network, message: _why);
      throw const FailedCallException(error: error);
    }
    return FileWritten(upload: "u", taken: offset + data.length);
  }

  @override
  Never noSuchMethod(Invocation invocation) =>
      throw UnimplementedError("No other calls here");
}
