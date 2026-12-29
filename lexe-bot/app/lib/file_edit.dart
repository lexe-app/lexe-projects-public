// The Files page's one edit of a file's text: the file that it goes on from,
// the text as its box holds it, its save through the core, and the write that
// replaces a file which a save found changed.

import 'dart:async' show Timer, scheduleMicrotask, unawaited;
import 'dart:convert' show utf8;

import 'package:app_rs_dart/ffi/app_rs.dart' show FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChangedFileSaveState,
        ErrorView,
        FailedFileSaveState,
        FileSaveState,
        FileView,
        HomeView,
        LoadingFileState,
        Newer,
        OnlineHomeState,
        SaveFileIntent,
        SavingFileSaveState,
        TextFileState;
import 'package:flutter/widgets.dart'
    show
        ChangeNotifier,
        FocusNode,
        TextEditingController,
        TextEditingValue,
        TextSelection,
        VoidCallback;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/transfers.dart' show writeBytes;

/// The largest text that may be edited, in bytes: past it, typing lags, as a
/// text field lays out all of its text again at each key.
const int maxEdit = 64 * 1024;

const String _windows = "\r\n";
const String _mark = "\u{feff}";

/// Whether all of `text`'s line ends are Windows', by the core's own rule for
/// a save: it has some, and no `\r` or `\n` outside them.
bool windowsEnds(String text) =>
    text.contains(_windows) && !RegExp(r"\r(?!\n)|(^|[^\r])\n").hasMatch(text);

/// `text`, a file's, as its box holds it, to read and to edit: Windows' line
/// ends as plain ones, as Enter puts none of theirs; without a byte-order
/// mark, which nobody sees go; and without its last line end, which would
/// show as an empty line. A save puts each back: [mended] the last line end,
/// and the core the others.
String toBox(String text) {
  final unmarked = text.startsWith(_mark) ? text.substring(1) : text;
  final plain = windowsEnds(text)
      ? unmarked.replaceAll(_windows, "\n")
      : unmarked;
  return plain.endsWith("\n") ? plain.substring(0, plain.length - 1) : plain;
}

/// What a box that held `was` holds once `now` is typed or pasted into it. A
/// line end that comes in as Windows', or as a `\r` alone, is a plain one, as
/// in a web page's text field: a paste would else put Windows' ends in a file
/// that has none. A text that shows such ends already is left as it comes.
TextEditingValue plainEnds(TextEditingValue was, TextEditingValue now) {
  if (was.text.contains("\r") || !now.text.contains("\r")) return now;
  String plain(String text) =>
      text.replaceAll(_windows, "\n").replaceAll("\r", "\n");
  int moved(int offset) =>
      offset < 0 ? offset : plain(now.text.substring(0, offset)).length;

  final selection = now.selection;
  return TextEditingValue(
    text: plain(now.text),
    selection: selection.copyWith(
      baseOffset: moved(selection.baseOffset),
      extentOffset: moved(selection.extentOffset),
    ),
  );
}

/// The box's `text` with the last line end of `was`, the file's text at Edit,
/// if it had one: the box shows none, so no edit there can take it from the
/// file.
String mended(String text, String was) => was.endsWith("\n") ? "$text\n" : text;

/// The box's `text`, mended, as the file is to have it: with the line ends
/// and the byte-order mark of `was`, the file's text before. Only for a write
/// that replaces the file whatever it holds: the core's save does this itself.
String toFile(String text, String was) {
  final whole = windowsEnds(was)
      ? text.replaceAll(RegExp(r"\r\n|\r|\n"), _windows)
      : text;
  final dropped = was.startsWith(_mark) && !whole.startsWith(_mark);
  return dropped ? "$_mark$whole" : whole;
}

/// What to do about a save of a file that changed, or is gone, since it was
/// opened: keep editing, discard the changes and show the file as it is, or
/// replace it with the text.
enum ChangedAnswer { keep, show, replace }

/// What an edit asks of the page that shows it.
abstract interface class FileEditHost {
  /// Asks what to do about a save that found the file `newer`. Gives none if
  /// the question closed unanswered, as when its edit ended.
  Future<ChangedAnswer?> askChanged(String name, Newer newer);

  /// Says why a save failed.
  void say(String why);

  /// Reads the open file again.
  void readFile();

  /// Lists the open file's folder again, as the file was written.
  void relist();

  /// The edit ended, its text saved.
  void saved();

  /// Asks its user whether the edit may go, if it has text that isn't saved
  /// or a save under way, and ends it unless the answer keeps it. Whether it
  /// ended. While a question of its own waits for an answer, it asks no
  /// other, and the edit stays.
  Future<bool> mayLeave();
}

/// The edits of files under way in one store's app, for whatever would take
/// an edit from its user, from outside its page, to ask of first: another
/// Files, which would take its open file from the core; what closes its
/// page; a restart.
class FileEdits extends ChangeNotifier {
  FileEdits._();

  final List<FileEdit> _edits = [];

  /// Whether a file is being edited.
  bool get editing => this._edits.isNotEmpty;

  /// Whether an edit has text that isn't saved, or a save under way: what is
  /// lost if the edit goes.
  bool get atStake => this._edits.any((edit) => edit.atStake);

  /// Whether what would end each edit may go on: asks an edit's own question
  /// where it is at stake, and ends each edit that its user doesn't keep.
  Future<bool> mayLeave() async {
    for (final edit in this._edits.reversed.toList()) {
      if (edit.editing && !await edit.host.mayLeave()) return false;
    }
    return true;
  }

  void _add(FileEdit edit) {
    this._edits.add(edit);
    edit.addListener(this.notifyListeners);
    this.notifyListeners();
  }

  void _remove(FileEdit edit) {
    edit.removeListener(this.notifyListeners);
    this._edits.remove(edit);
    // An edit may end as its page is taken down, when no widget can be told.
    scheduleMicrotask(this.notifyListeners);
  }
}

final Expando<FileEdits> _perStore = Expando();

/// The edits of files under way in `store`'s app.
FileEdits editsOf(ClientStore store) => _perStore[store] ??= FileEdits._();

/// The file that an edit goes on from.
typedef _Began = ({
  String home,
  String path,
  String asked,
  String name,
  String text,
  int size,
  String version,
});

/// The Files page's edit of the open file's text, and the box that the text
/// shows in, while it is read too. From Edit on, the edit holds on to the
/// file as it was then, whatever the views say of it or its home, so that
/// nothing typed is lost.
class FileEdit extends ChangeNotifier {
  FileEdit({required this.store, required this.host});

  final ClientStore store;
  final FileEditHost host;

  /// How long a save waits for the core to show that it began, where the
  /// file's last save ended as this one may. The core sends nothing of an end
  /// that changes nothing, so no update can be waited for: only the time in
  /// which one would have come.
  static const Duration unansweredAfter = Duration(seconds: 1);

  /// The text as it shows: a file's, to read, or an edit's. Made anew as an
  /// edit begins and as it ends, so that undo goes back no further.
  TextEditingController box = TextEditingController();

  /// The boxes that [box] replaced, which a text field may still hold.
  final List<TextEditingController> _replaced = [];

  final FocusNode focus = FocusNode(debugLabel: "The open file's text");

  /// As it was at Edit, or as a save or a write of the edit's text has left
  /// it since.
  _Began? _began;

  /// The file's text at Edit, whose last line end, if it had one, the box
  /// leaves out until the edit ends, whatever the edit goes on from by then.
  String _first = "";

  /// The text that the edit goes on from, as the box had it.
  String _original = "";

  bool _unsaved = false;

  /// A `save_file` went, and how it ended hasn't shown.
  bool _sent = false;

  /// The core has shown that save under way, so its end will show too.
  bool _shown = false;

  /// How the file's last save had ended, as that one went.
  FileSaveState? _last;

  /// The write that replaces the file is under way.
  bool _writing = false;

  /// What that write wrote shows until the file is read again.
  bool _held = false;

  /// That read has begun.
  bool _rereading = false;

  /// The text that the edit's last save or write took from the box, until
  /// the edit goes on from the file that holds it.
  String? _taking;

  /// Counts the edits begun and ended, to tell this edit from a later one
  /// once a question or a write has been waited for.
  int _edits = 0;

  Timer? _unanswered;

  /// Stops the edit taking the store's errors, while it takes them.
  VoidCallback? _refusals;

  bool get editing => this._began != null;

  /// The edited file's name.
  String get name => this._began?.name ?? "";

  /// The edited file's home.
  String? get home => this._began?.home;

  /// The size of the file that the edit goes on from.
  int? get size => this._began?.size;

  /// Whether the text has changes that aren't saved.
  bool get unsaved => this._unsaved;

  /// Whether a save, or the write that replaces the file, is under way.
  bool get saving => this._sent || this._writing;

  /// Whether the edit has text that isn't saved, or is [saving]: what is
  /// lost if it goes.
  bool get atStake => this._unsaved || this.saving;

  /// Whether the text takes no change now: while it is [saving], while what
  /// was written waits to be read, and while a save from before this edit is
  /// still under way, during which the core takes no other.
  bool get busy =>
      this.saving || this._held || this._file?.save is SavingFileSaveState;

  /// Whether the save waits for its home to wake.
  bool get waking => switch (this._file?.save) {
    SavingFileSaveState(:final waking) => this._sent && waking,
    _ => false,
  };

  /// Whether the box takes what is typed.
  bool get takes => this.editing && !this.busy;

  /// The edited file as its home's view has it now, if it shows there. It is
  /// found by the path it was asked for by, which stays as it is read again:
  /// its own is that one until the home answers with how it resolved.
  FileView? get _file {
    final began = this._began;
    if (began == null) return null;
    final file = this.store.home(began.home)?.files.file;
    return file?.askedPath == began.asked ? file : null;
  }

  /// The text as edited, as the file is to hold it.
  String get _draft => mended(this.box.text, this._first);

  /// `text`, a file's that the edit may go on from, as this edit's box holds
  /// it: with its last line end, if the text at Edit had none.
  String _boxed(String text) {
    final boxed = toBox(text);
    return this._first.endsWith("\n") ? boxed : mended(boxed, text);
  }

  @override
  void dispose() {
    this._end();
    this.box.dispose();
    for (final box in this._replaced) {
      box.dispose();
    }
    this.focus.dispose();
    super.dispose();
  }

  /// Shows `text`, a file's, to read. An edit's text is its user's, whatever
  /// comes of the file: it stays.
  void show(String text) {
    if (this.editing) return;
    final shown = toBox(text);
    if (this.box.text != shown) this.box.text = shown;
  }

  /// Puts `text` in a new box, with what was selected in the old one if it
  /// held the same text.
  void _fill(String text) {
    final old = this.box;
    old.removeListener(this._typed);
    this._replaced.add(old);
    final selection = old.text == text
        ? old.selection
        : const TextSelection.collapsed(offset: -1);
    this.box = TextEditingController.fromValue(
      TextEditingValue(text: text, selection: selection),
    );
  }

  /// Begins to edit `file`, which is named `name` and shows as text, on
  /// `home`.
  void start(HomeView home, FileView file, String name) {
    final (state, version) = (file.state, file.version);
    if (this.editing || state is! TextFileState || version == null) return;
    // Dart drops a byte-order mark as it decodes, so the text is then three
    // bytes short of its file.
    final marked = state.size == utf8.encode(state.text).length + 3;
    this._edits++;
    this._began = (
      home: home.id,
      path: file.path,
      asked: file.askedPath,
      name: name,
      text: marked ? "$_mark${state.text}" : state.text,
      size: state.size,
      version: version,
    );
    this._first = state.text;
    this._original = toBox(state.text);
    this._unsaved = false;
    this._fill(this._original);
    this.box.addListener(this._typed);
    this.store.homes.addListener(this._homesChanged);
    editsOf(this.store)._add(this);
    this.notifyListeners();
  }

  /// Ends the edit, whatever was typed, and what it waited for. The box then
  /// shows the file to read: as its home's view has it, or else as the edit
  /// began from it.
  void stop() {
    final began = this._began;
    if (began == null) return;
    final state = this._file?.state;
    this._end();
    this._fill(toBox(state is TextFileState ? state.text : began.text));
    this.notifyListeners();
  }

  void _end() {
    if (this._began == null) return;
    this._edits++;
    this._began = null;
    this._taking = null;
    this._last = null;
    this._unsaved = false;
    this._sent = this._shown = false;
    this._writing = this._held = this._rereading = false;
    this._settled();
    this.box.removeListener(this._typed);
    this.store.homes.removeListener(this._homesChanged);
    editsOf(this.store)._remove(this);
  }

  /// A save's end has shown, or will show by the home's view alone.
  void _settled() {
    this._unanswered?.cancel();
    this._unanswered = null;
    this._refusals?.call();
    this._refusals = null;
  }

  void _typed() {
    final unsaved = this.box.text != this._original;
    if (unsaved == this._unsaved) return;
    this._unsaved = unsaved;
    this.notifyListeners();
  }

  /// Saves the text over the file that the edit goes on from. The edit ends
  /// once the save lands, and goes on if it fails. Whether the file is still
  /// that one is the save's to find, also where the page says that it
  /// changed: the core knows a change that is this text, left by a save
  /// whose answer was lost, and one that was changed back.
  void save() {
    final began = this._began;
    if (began == null || !this._unsaved || this.busy) return;
    final text = this._taking = this._draft;
    this._last = this._file?.save;
    this._sent = true;
    this._shown = false;
    // The core answers a save that it refuses with an error, and nothing
    // else.
    this._refusals = this.store.takeErrors(this._refused);
    if (this._last != null) {
      this._unanswered = Timer(FileEdit.unansweredAfter, () {
        if (this._sent && !this._shown) this._took(this._file?.save);
      });
    }
    this.notifyListeners();
    this.store.dispatch(
      SaveFileIntent(
        home: began.home,
        path: began.path,
        text: text,
        base: began.version,
      ),
    );
  }

  /// Takes `error`, the client's, as the refusal of a save that hasn't shown
  /// under way, and says it where the edit is: whether it took it.
  bool _refused(ErrorView error) {
    if (!this._sent || this._shown) return false;
    this._sent = false;
    this._settled();
    this.host.say(error.message);
    this.notifyListeners();
    return true;
  }

  void _homesChanged() {
    if (!this.editing) return;
    final file = this._file;
    final save = file?.save;
    // A save that seemed refused, or to have ended as the last one did, is
    // under way after all: the error was of something else, or the core was
    // slow to show it.
    if (!this._sent && this._taking != null && save is SavingFileSaveState) {
      this._sent = true;
    }
    if (this._sent) {
      if (save is SavingFileSaveState) {
        this._shown = true;
        this._settled();
      } else if (this._shown || save != this._last) {
        return this._took(save);
      }
    }
    if (this._held) this._reread(file);
    if (this.editing) this.notifyListeners();
  }

  /// What the save came to: `save`, or none once it landed.
  void _took(FileSaveState? save) {
    final began = this._began;
    if (began == null) return;
    final file = this._file;
    this._sent = this._shown = false;
    this._last = null;
    this._settled();
    switch (save) {
      case ChangedFileSaveState():
        unawaited(this._ask(file?.newer ?? Newer.changed));
      case FailedFileSaveState(:final why):
        this.host.say(why);
      case SavingFileSaveState():
        break;
      case null:
        // With no other version to show, nothing came of the save, as where
        // the view is no longer the home's: the edit stays.
        final version = file?.version;
        if (version != null && version != began.version) {
          this.host.relist();
          return this._landed();
        }
    }
    this.notifyListeners();
  }

  /// The file holds the text that was taken from the box. Ends the edit,
  /// unless the box has other text by now: the edit then goes on, with that
  /// text yet to save, and nothing in the box is touched. It goes on from the
  /// file as it shows, if what shows is known to be the file as `read` since.
  void _landed({bool read = true}) {
    final began = this._began;
    if (began == null) return;
    if (this._draft == this._taking) {
      this.stop();
      return this.host.saved();
    }
    final file = this._file;
    final state = file?.state;
    final version = file?.version;
    if (read && state is TextFileState && version != null) {
      this._began = (
        home: began.home,
        path: began.path,
        asked: began.asked,
        name: began.name,
        text: state.text,
        size: state.size,
        version: version,
      );
      this._original = this._boxed(state.text);
    }
    this._taking = null;
    this._held = this._rereading = false;
    this._unsaved = this.box.text != this._original;
    this.notifyListeners();
  }

  /// Asks what to do about a file that a save found `newer`, and does it.
  Future<void> _ask(Newer newer) async {
    final edit = this._edits;
    final answer = await this.host.askChanged(this.name, newer);
    // The edit may have ended meanwhile, and the question with it.
    if (this._edits != edit) return;
    switch (answer) {
      case ChangedAnswer.show:
        this.stop();
        this.host.readFile();
      case ChangedAnswer.replace:
        await this._replace();
      case ChangedAnswer.keep || null:
        break;
    }
  }

  /// Writes the text over the file, whatever it holds, then reads it again.
  Future<void> _replace() async {
    final began = this._began;
    if (began == null) return;
    final edit = this._edits;
    this._writing = true;
    this.notifyListeners();
    final typed = this._draft;
    final text = toFile(typed, began.text);
    final data = utf8.encode(text);
    try {
      await writeBytes(
        this.store.fileCalls,
        home: began.home,
        path: began.path,
        data: data,
        replace: true,
      );
    } on FailedCallException catch (e) {
      // The page may have gone meanwhile, and another file be open.
      if (this._edits != edit) return;
      this._writing = false;
      this.host.say(e.error.message);
      return this.notifyListeners();
    }
    if (this._edits != edit) return;

    // The box keeps what was written, still saving, until the file is read.
    this._held = true;
    this._rereading = false;
    this._taking = typed;
    this._began = (
      home: began.home,
      path: began.path,
      asked: began.asked,
      name: began.name,
      text: text,
      size: data.length,
      version: began.version,
    );
    this._original = this._boxed(text);
    this._unsaved = this.box.text != this._original;
    this._writing = false;
    this.notifyListeners();
    this.host.relist();
    this.host.readFile();
    // The home or the file may have gone during the write, of which no update
    // may tell again.
    if (this._edits == edit && this._held) this._reread(this._file);
  }

  /// A write that replaced the file ends once the file is read again: the box
  /// keeps its look until then, and gives way once, to the file as it reads
  /// now. The text is written, so it ends as well where no read will tell:
  /// the home is out of reach before it answers, or the file has gone from
  /// view.
  void _reread(FileView? file) {
    final began = this._began;
    if (began == null) return;
    final state = file?.state;
    final online = this.store.home(began.home)?.state is OnlineHomeState;
    if (state == null || !online) {
      this._landed(read: false);
    } else if (state is LoadingFileState) {
      this._rereading = true;
    } else if (this._rereading ||
        (state is TextFileState && this._boxed(state.text) == this._original)) {
      this._landed();
    }
  }
}
