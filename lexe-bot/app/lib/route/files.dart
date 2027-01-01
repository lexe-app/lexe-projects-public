// Files: what is on a home's computer, read live from it while its session
// is open, with uploads, downloads, new folders, renames and deletions, a
// text file's edits, and a cloud home's Trash.

import 'dart:async' show StreamSubscription, Timer, unawaited;
import 'dart:convert' show utf8;
import 'dart:math' show max, min;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show FailedCallException, trashNote;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        BinaryFileState,
        CloseFileIntent,
        CopyView,
        FailedFileShareView,
        FailedFileState,
        FailedFolderState,
        FailedTrashState,
        FileEntryView,
        FileKind,
        FileShareView,
        FileState,
        FootnotesMdBlock,
        HeadingMdBlock,
        HomeKind,
        HomeView,
        ListFilesIntent,
        ListTrashIntent,
        ListedFolderState,
        ListedTrashState,
        LoadingFileState,
        LoadingFolderState,
        LoadingTrashState,
        MdBlock,
        Newer,
        ReadFileIntent,
        ShareFileIntent,
        SharedFileShareView,
        SharingFileShareView,
        TextFileState,
        TooLargeFileState,
        TrashEntryView,
        WakeIntent;
import 'package:file_selector/file_selector.dart' as file_selector;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyDownEvent, KeyRepeatEvent, LogicalKeyboardKey;
import 'package:lexe_bot/date_format.dart' show formatWhenAgo;
import 'package:lexe_bot/file_edit.dart'
    show ChangedAnswer, FileEdit, FileEditHost, editsOf, maxEdit;
import 'package:lexe_bot/files.dart'
    show
        Crumb,
        FilesNotice,
        FilesPlace,
        NoticeAction,
        badName,
        baseName,
        childPath,
        copyNotice,
        crumbs,
        filesNotice,
        isCsv,
        isEditable,
        isPdf,
        isPicture,
        pageCount,
        pageEntries,
        parentPath,
        textPieces,
        trailText;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/tabs.dart' show tabPanelsOf;
import 'package:lexe_bot/transfers.dart' show FileCalls, openPdf;
import 'package:lexe_bot/widget/blocks.dart' show MessageSelection, formatBytes;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        DialogWords,
        ErrorLine,
        ErrorWithButton,
        Spinner,
        WarningCallout,
        confirmForGood,
        isApple,
        isDesktop,
        openPage,
        smallFilled,
        smallOutlined,
        textWidths;
import 'package:lexe_bot/widget/composer.dart' show PickFiles;
import 'package:lexe_bot/widget/drop.dart'
    show DashedOutline, Dropped, FileDrop;
import 'package:lexe_bot/widget/file_edit.dart'
    show
        FileText,
        FileTextState,
        askAboutNewer,
        askDiscard,
        askLeaveSaving,
        fileTextStyle;
import 'package:lexe_bot/widget/file_picture.dart' show FilePicture;
import 'package:lexe_bot/widget/homes.dart' show showPairDialog;
import 'package:lexe_bot/widget/markdown.dart' show Markdown;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu, MoreMenuItem;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;
import 'package:lexe_bot/widget/pager.dart' show Pager;
import 'package:lexe_bot/widget/shared_link.dart' show CopyLink, sharedLinks;
import 'package:lexe_bot/widget/transfers.dart' show TransferList;

/// Opens the files of `home`, else of the home where new chats go: a page
/// on a phone, a dialog on a wide screen. With `file`, opens that file, in
/// its folder; else with `folder`, opens at that folder. The core holds one
/// open file a home, so another Files would take the file of an edit under
/// way from it, and the edit could save no more: its question comes first,
/// and no Files opens over an edit that its user keeps.
Future<void> openFilesPage(
  BuildContext context,
  ClientStore store, {
  String? home,
  String? file,
  String? folder,
}) async {
  final edits = editsOf(store);
  if (edits.editing && (!await edits.mayLeave() || !context.mounted)) return;
  await openPage(
    context,
    (inDialog) => FilesPage(
      store: store,
      inDialog: inDialog,
      home: home,
      file: file,
      folder: folder,
    ),
  );
}

/// A home's files: the folder shown, its path as a trail up, and what it
/// holds; or a file, in the list's place, as the home reads it whole or
/// by ranges. A home out of reach says so, and
/// offers its wake or pairing, but the page itself wakes nothing, over what
/// this device has of the folder or file, if it has it. A home
/// that takes the calls that change files offers to upload, make a folder,
/// and download, rename or delete each entry. A home with a Trash offers it,
/// in the list's place, and a delete where the folder trashes moves the
/// entry there at once, with a way to undo it. As a page, not a dialog, the
/// system's back goes up a folder, or closes the file or the Trash, before it
/// leaves. A text that its home lets change is edited where it shows, or in
/// the place of what it renders as, and nothing leaves an edit without asking
/// about its changes.
///
/// Inside another page, it stays on one home and has no way out of its own:
/// the page around it answers the system's back, and asks [editsOf] before it
/// takes this away.
class FilesPage extends StatefulWidget {
  const FilesPage({
    super.key,
    required this.store,
    this.inDialog = false,
    this.pickFiles = file_selector.openFiles,
    this.home,
    this.file,
    this.folder,
  }) : trash = false,
       onPlace = null,
       changes = null;

  /// Files at `place`, inside another page, which hears of each move.
  FilesPage.inside({
    super.key,
    required this.store,
    this.pickFiles = file_selector.openFiles,
    required FilesPlace place,
    required ValueChanged<FilesPlace> this.onPlace,
    this.changes,
  }) : inDialog = false,
       home = place.home,
       file = place.file,
       folder = place.folder,
       trash = place.trash;

  final ClientStore store;

  /// Shown in a dialog, rather than as a page.
  final bool inDialog;
  final PickFiles pickFiles;

  /// The home shown first; else the one where new chats go.
  final String? home;

  /// The path of the file shown first, read as any other: a hidden one too.
  final String? file;

  /// The path of the folder shown first, unless [file] is: its own then, or
  /// with neither, the agent's working directory.
  final String? folder;

  /// Shows the Trash first.
  final bool trash;

  /// Told where the page is after each move, inside another page.
  final ValueChanged<FilesPlace>? onPlace;

  /// Tells that files may have changed, for the folder to be listed again. A
  /// file open and the Trash stay as they were read.
  final Listenable? changes;

  /// Shown inside another page, rather than as a page or in a dialog.
  bool get inside => this.onPlace != null;

  @override
  State<FilesPage> createState() => _FilesPageState();
}

/// A file open in the list's place, and its size as listed, if it was.
typedef _OpenFile = ({String path, String name, int? size});

/// An open file as its home read it, with what of it shows: a picture's
/// bytes, or else, of a text that no [FileText] shows, pieces to lay out.
typedef _Read = ({FileState state, Uint8List? picture, List<String>? pieces});

/// The Trash, shown in the list's place, with its entries as they were,
/// shown while it's listed again.
typedef _Trash = ({List<TrashEntryView>? kept});

class _FilesPageState extends State<FilesPage> implements FileEditHost {
  /// The home picked here; else the one where new chats go.
  String? picked;

  /// The folder asked for.
  String path = "";

  /// The number of the folder's page that shows, from 1. A number past its
  /// last page shows the last, and stays as it is.
  int pageNumber = 1;

  /// The page each folder showed when a folder in it was opened, which going
  /// up shows again, once.
  final Map<String, int> leftAt = {};

  _OpenFile? open;

  _Trash? trash;

  /// The open file as its home last gave it. An update that brings it again,
  /// equal but anew, keeps this one, so its picture isn't decoded again.
  _Read? read;

  /// The folder's listing as it was, shown while it's listed again.
  ListedFolderState? kept;

  /// Whether the folder's hidden entries show, for the page's life.
  bool showHidden = false;

  /// Why the last change failed.
  String? problem;

  /// The home and folder last asked of the client.
  (String, String)? asked;

  late final StreamSubscription<({String home, String folder})> uploads;

  /// The open file's edit, and the box that its text shows in.
  late final FileEdit edit;

  /// How many questions about [edit] wait for an answer: one, or a second
  /// that a save's end brought over the first.
  int asking = 0;

  /// The edited file's home as it was at Edit.
  HomeView? editedHome;

  /// Whether the file was edited, and its text busy, as [edit] last told.
  ({bool editing, bool busy}) told = (editing: false, busy: false);

  /// How far a rendered page was scrolled as its source took its place.
  double? readAt;

  /// Runs for a moment after one set of the head's buttons gave way to the
  /// other, which then takes no press: a double click's second would land on
  /// the button that came under the pointer.
  Timer? switched;

  /// Runs for a while after a save landed, when Download takes no press: one
  /// may be meant for Save, whose place it took.
  Timer? landed;

  /// The most height that the bars under the open file's text have had, with
  /// the room round them. The page keeps it at its end while the file is
  /// open, so that the end of the text stays put as a bar goes.
  double barRoom = 0;

  /// What scrolls, which keeps its place while one file is open, though it
  /// goes in and out of a [MessageSelection]. A new one as a file opens or
  /// closes makes the file and its folder each begin at the top.
  GlobalKey scroller = GlobalKey();
  final head = GlobalKey();
  final text = GlobalKey<FileTextState>();

  /// Has the focus while anything in the page does.
  final scope = FocusScopeNode(debugLabel: "Files");

  /// Has the focus while anything in the open file's head does.
  final headFocus = FocusNode(canRequestFocus: false, skipTraversal: true);
  final editButton = FocusNode(debugLabel: "Edit");

  /// The key that [onKey] last acted on, whose repeats [onHeld] takes.
  LogicalKeyboardKey? held;

  ClientStore get store => this.widget.store;

  /// The home picked, or where new chats go; none if the picked one is gone,
  /// unless a file of it is edited.
  HomeView? get home => switch (this.picked) {
    final picked? =>
      this.store.home(picked) ?? (this.edit.editing ? this.editedHome : null),
    null => this.store.selectedHome ?? this.store.homes.value.firstOrNull,
  };

  /// The folder as its home resolved it, once listed, else as asked.
  String get shownPath => this.home?.files.folder?.path ?? this.path;

  @override
  void initState() {
    super.initState();
    if (!this.widget.inside) tabPanelsOf(this.store).filesOpened();
    this.edit = FileEdit(store: this.store, host: this)
      ..addListener(this.editTold);
    this.picked = this.widget.home;
    this.path = this.widget.folder ?? "";
    if (this.widget.file case final file?) {
      this.path = parentPath(file);
      this.open = (path: file, name: baseName(file), size: null);
    }
    this.store.homes
      ..addListener(this.list)
      ..addListener(this.keepRead);
    this.uploads = this.store.transfers.uploaded.listen((uploaded) {
      final shown = (uploaded.home, uploaded.folder);
      if (shown == (this.home?.id, this.shownPath)) this.relist();
    });
    this.widget.changes?.addListener(this.relist);
    this.list();
    this.readFile();
    if (this.widget.trash) {
      this.trash = (kept: null);
      this.listTrash();
    }
  }

  /// Closes the file as the page is taken away, not once it is disposed of:
  /// another Files in its place has opened its own by then, and the home
  /// holds one.
  @override
  void deactivate() {
    if (!this.store.isClosed) this.closeFile();
    super.deactivate();
  }

  @override
  void dispose() {
    this.store.homes
      ..removeListener(this.list)
      ..removeListener(this.keepRead);
    this.widget.changes?.removeListener(this.relist);
    unawaited(this.uploads.cancel());
    this.switched?.cancel();
    this.landed?.cancel();
    this.edit
      ..removeListener(this.editTold)
      ..dispose();
    FocusManager.instance.removeEarlyKeyEventHandler(this.onHeld);
    this.scope.dispose();
    this.headFocus.dispose();
    this.editButton.dispose();
    if (!this.widget.inside) tabPanelsOf(this.store).filesClosed();
    super.dispose();
  }

  /// Tells the page around this one where it is.
  void tellPlace() {
    final home = this.picked ?? this.home?.id;
    if (home == null) return;
    this.widget.onPlace?.call((
      home: home,
      folder: this.path,
      file: this.open?.path,
      trash: this.trash != null,
    ));
  }

  /// Asks for the folder shown, unless it was asked for already.
  void list() {
    final home = this.home;
    if (home == null || this.asked == (home.id, this.path)) return;
    this.asked = (home.id, this.path);
    this.kept = null;
    this.store.dispatch(ListFilesIntent(home: home.id, path: this.path));
  }

  /// Lists the folder again, showing it as it was meanwhile.
  @override
  void relist() {
    final home = this.home;
    if (home == null || !this.mounted) return;
    if (home.files.folder?.state case final ListedFolderState listed) {
      this.setState(() => this.kept = listed);
    }
    this.store.dispatch(ListFilesIntent(home: home.id, path: this.path));
  }

  /// Shows page `page` of the folder at `path`, forgetting the page it was
  /// left at.
  Future<void> go(String path, {int page = 1}) async {
    if (this.edit.editing && !await this.mayLeave()) return;
    this.leftAt.remove(path);
    this.setState(() {
      this.closeFile();
      this.trash = null;
      this.path = path;
      this.pageNumber = page;
      this.problem = null;
    });
    this.list();
    this.tellPlace();
  }

  /// Shows the files of home `id`, from its agent's working directory.
  Future<void> pickHome(String? id) async {
    if (this.edit.editing && !await this.mayLeave()) return;
    this.closeFile();
    this.picked = id;
    this.asked = null;
    this.leftAt.clear();
    await this.go("");
  }

  /// Closes the file open or the Trash, or goes up a folder, to the page it
  /// was left at: from a computer's shared folder, to the list of them.
  Future<void> up() async {
    if (this.edit.editing && !await this.mayLeave()) return;
    if (this.open != null) {
      this.setState(this.closeFile);
      return this.tellPlace();
    }
    if (this.trash != null) return this.closeTrash();
    final share = this.home?.files.folder?.share;
    final shown = this.shownPath;
    final to = shown == share ? "" : parentPath(shown);
    await this.go(to, page: this.leftAt[to] ?? 1);
  }

  /// Leaves the page, from wherever it is.
  Future<void> close() async {
    final navigator = Navigator.of(this.context);
    if (this.edit.editing && !await this.mayLeave()) return;
    navigator.pop();
  }

  /// Shows page `page` of the folder, from the top of the list that
  /// `context` is in.
  void turnTo(BuildContext context, int page) {
    this.setState(() => this.pageNumber = page);
    Scrollable.of(context).position.jumpTo(0);
  }

  /// Opens the file `entry`, at `path`, in the list's place.
  void openFile(String path, FileEntryView entry) {
    this.setState(() {
      this.open = (path: path, name: entry.name, size: entry.size);
      this.scroller = GlobalKey();
    });
    this.readFile();
    this.tellPlace();
  }

  /// Asks the home for the file open, anew.
  @override
  void readFile() {
    final (home, open) = (this.home, this.open);
    if (home == null || open == null) return;
    this.store.dispatch(ReadFileIntent(home: home.id, path: open.path));
  }

  /// Opens the PDF `name`, read whole as `data`, in the system's viewer,
  /// or shows why it couldn't.
  Future<void> showPdf(String name, Uint8List data) async {
    final why = await openPdf(this.store.transfers.saver, name, data);
    if (why != null && this.mounted) this.setState(() => this.problem = why);
  }

  /// Closes the file open, if one is, on its home too.
  void closeFile() {
    final home = this.home;
    if (this.open == null) return;
    this.open = null;
    this.scroller = GlobalKey();
    this.read = null;
    this.readAt = null;
    this.barRoom = 0;
    if (home != null) this.store.dispatch(CloseFileIntent(home: home.id));
  }

  /// Shows the Trash in the list's place, and lists it.
  void openTrash() {
    this.setState(() {
      this.trash = (kept: null);
      this.problem = null;
    });
    this.listTrash();
    this.tellPlace();
  }

  /// Lists the Trash again, showing it as it was meanwhile: as the home last
  /// listed it, even before it showed here, so that it shows as loading
  /// only until it's first listed.
  void listTrash() {
    final home = this.home;
    if (home == null || !this.mounted || this.trash == null) return;
    if (home.files.trash case ListedTrashState(:final entries)) {
      this.setState(() => this.trash = (kept: entries));
    }
    this.store.dispatch(ListTrashIntent(home: home.id));
  }

  /// Shows the folder in the Trash's place again, listed anew, as an entry
  /// put back may be in it.
  void closeTrash() {
    this.setState(() {
      this.trash = null;
      this.problem = null;
    });
    this.relist();
    this.tellPlace();
  }

  /// Asks anew for what shows: the file open, the Trash, or the folder.
  void refresh() {
    if (this.open != null) return unawaited(this.showNew());
    if (this.trash != null) return this.listTrash();
    this.relist();
  }

  /// Shows the open file as it is now, once any edit of it may go, but not
  /// while it saves.
  Future<void> showNew() async {
    if (this.edit.editing) {
      if (this.edit.busy || !await this.mayLeave()) return;
    }
    this.readFile();
  }

  // --- Editing --- //

  /// Makes the open file's text editable where it is, or its source in the
  /// place of what it renders as, on `home`, which the page then stays on.
  void startEdit(HomeView home) {
    final (file, open) = (home.files.file, this.open);
    if (file == null || open == null) return;
    final state = this.read?.state;
    if (state is TextFileState && state.markdown != null) {
      this.readAt = this.scrolled?.pixels;
    }
    this.picked = home.id;
    this.editedHome = home;
    // The field is made anew, and hears only of a focus that it gets then.
    this.edit.focus.unfocus();
    this.edit.start(home, file, open.name);
    this.afterFrame(() {
      final head = this.head.currentContext?.findRenderObject();
      if (!this.edit.editing || head is! RenderBox) return;
      final under = head.localToGlobal(Offset(0, head.size.height)).dy;
      this.text.currentState?.begin(under);
    });
  }

  /// Ends the edit, once its changes, if any, may go. Not while it saves.
  Future<void> cancelEdit() async {
    final edit = this.edit;
    if (!edit.editing || edit.busy) return;
    if (edit.unsaved && !await this.ask(askDiscard)) return;
    edit.stop();
  }

  /// Asks whether the page may leave the file being edited, if anything is at
  /// stake, and ends the edit if so. It asks one question at a time: while
  /// one waits for its answer, what asks from outside the page, as a quit
  /// does, may not go on.
  @override
  Future<bool> mayLeave() async {
    if (this.asking > 0) return false;
    final edit = this.edit;
    final asks = edit.saving
        ? askLeaveSaving
        : edit.unsaved
        ? askDiscard
        : null;
    if (asks != null && !await this.ask(asks)) return false;
    if (!this.mounted) return false;
    edit.stop();
    return true;
  }

  /// Asks `question` over the text being edited. If the edit then goes on,
  /// the text has the focus again, with the page where it was.
  Future<T> ask<T>(
    Future<T> Function(BuildContext context, FileEdit edit) question,
  ) async {
    this.text.currentState?.hold();
    this.asking++;
    final T answer;
    try {
      answer = await question(this.context, this.edit);
    } finally {
      this.asking--;
    }
    this.focusText(always: true);
    return answer;
  }

  @override
  Future<ChangedAnswer?> askChanged(String name, Newer newer) =>
      this.ask((context, edit) => askAboutNewer(context, edit, newer));

  @override
  void saved() {
    this.landed?.cancel();
    this.landed = Timer(const Duration(seconds: 1), () => this.setState(() {}));
  }

  /// Follows the edit as it begins, ends, or its text takes changes again.
  void editTold() {
    final was = this.told;
    final now = this.told = (editing: this.edit.editing, busy: this.edit.busy);
    if (now.editing == was.editing) {
      // Save, pressed, may have had the focus, and lost it while disabled.
      if (was.busy && !now.busy) this.focusText();
      return;
    }

    this.switched?.cancel();
    this.switched = Timer(
      const Duration(milliseconds: 300),
      () => this.setState(() {}),
    );
    if (now.editing) return;
    final readAt = this.readAt;
    this.readAt = null;
    this.afterFrame(() {
      final scrolled = this.scrolled;
      if (readAt != null && scrolled != null) {
        scrolled.jumpTo(min(readAt, scrolled.maxScrollExtent));
      }
      if (this.focusStrays && this.editButton.context != null) {
        this.editButton.requestFocus();
      }
    });
  }

  /// Gives the text being edited the focus, if [focusStrays], or `always`,
  /// but never from under a dialog.
  void focusText({bool always = false}) => this.afterFrame(() {
    if (!this.edit.editing || !this.onTop) return;
    if (always || this.focusStrays) this.text.currentState?.focus();
  });

  /// Whether no dialog or page is over this one.
  bool get onTop => ModalRoute.of(this.context)?.isCurrent ?? true;

  /// Whether the focus is the edit's to move: in the open file, or nowhere in
  /// the page, as after a button that had it was disabled, or while a dialog
  /// over the page goes. Elsewhere, the user has put it there: in what is
  /// around the page too, where it is inside another.
  bool get focusStrays {
    if (!this.onTop) return false;
    final at = FocusManager.instance.primaryFocus;
    return at == null ||
        at is FocusScopeNode ||
        (!this.widget.inside && !this.scope.hasFocus) ||
        this.edit.focus.hasFocus ||
        this.headFocus.hasFocus;
  }

  /// Where the page is scrolled, once a file shows. The page has no
  /// controller of its own, which would keep a phone's status bar from
  /// scrolling it to its top.
  ScrollPosition? get scrolled => switch (this.head.currentContext) {
    final head? => Scrollable.maybeOf(head)?.position,
    null => null,
  };

  /// Does `job` once the next frame is laid out, if the page is there still.
  void afterFrame(VoidCallback job) {
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (this.mounted) job();
      })
      ..ensureVisualUpdate();
  }

  /// While a file is edited, Escape cancels the edit, unless it is an input
  /// method's, and Command-S or Control-S saves it: once, however long it is
  /// held.
  KeyEventResult onKey(FocusNode node, KeyEvent event) {
    if (!this.edit.editing) return KeyEventResult.ignored;
    const escape = SingleActivator(LogicalKeyboardKey.escape);
    final save = SingleActivator(
      LogicalKeyboardKey.keyS,
      meta: isApple,
      control: !isApple,
    );
    final keyboard = HardwareKeyboard.instance;
    final saves = save.accepts(event, keyboard);
    final cancels =
        escape.accepts(event, keyboard) &&
        !this.edit.box.value.composing.isValid;
    if (!saves && !cancels) return KeyEventResult.ignored;
    if (event is! KeyDownEvent) return KeyEventResult.handled;
    this.held = event.logicalKey;
    FocusManager.instance
      ..removeEarlyKeyEventHandler(this.onHeld)
      ..addEarlyKeyEventHandler(this.onHeld);
    if (saves) {
      this.edit.save();
    } else {
      unawaited(this.cancelEdit());
    }
    return KeyEventResult.handled;
  }

  /// Takes the repeats of the key [held], before anything else can: the
  /// question that it asked, or the dialog once the edit has ended.
  KeyEventResult onHeld(KeyEvent event) {
    if (event is KeyRepeatEvent && event.logicalKey == this.held) {
      return KeyEventResult.handled;
    }
    if (event is KeyDownEvent || event.logicalKey == this.held) {
      FocusManager.instance.removeEarlyKeyEventHandler(this.onHeld);
    }
    return KeyEventResult.ignored;
  }

  /// Whether `state`, of the file `name`, shows in a [FileText]: a text that
  /// shows as it is, and isn't too long to edit.
  static bool inField(FileState? state, String name) =>
      state is TextFileState &&
      state.markdown == null &&
      state.size <= maxEdit &&
      isEditable(name);

  /// Keeps the room that the bars under a text take, `height`, once they are
  /// laid out.
  void keepRoom(double height) {
    if (!this.mounted || this.open == null || height <= this.barRoom) return;
    this.setState(() => this.barRoom = height);
  }

  /// Keeps the open file as its home gave it, unless it's equal to [read].
  void keepRead() {
    final state = this.home?.files.file?.state;
    final open = this.open;
    if (open == null || state == null || state == this.read?.state) return;
    final shows = isPicture(open.name);
    this.read = switch (state) {
      // An SVG is text.
      TextFileState(:final text) when shows => (
        state: state,
        picture: utf8.encode(text),
        pieces: null,
      ),
      BinaryFileState(:final data) when shows => (
        state: state,
        picture: data,
        pieces: null,
      ),
      TextFileState(markdown: null, :final text)
          when !inField(state, open.name) =>
        (state: state, picture: null, pieces: textPieces(text)),
      _ => (state: state, picture: null, pieces: null),
    };
    if (state case TextFileState(:final text) when inField(state, open.name)) {
      this.edit.show(text);
    }
  }

  /// Asks the computer of `home`, else of the home shown, for a change with
  /// `call`, then lists again what shows, the folder or the Trash; a refusal
  /// shows. With `home`, the page may be gone by then.
  Future<void> change(
    Future<void> Function(FileCalls calls, String home) call, {
    String? home,
  }) async {
    final id = home ?? this.home?.id;
    if (id == null) return;
    if (this.mounted) this.setState(() => this.problem = null);
    try {
      await call(this.store.fileCalls, id);
    } on FailedCallException catch (e) {
      if (this.mounted) this.setState(() => this.problem = e.error.message);
    }
    if (this.trash != null) return this.listTrash();
    this.relist();
  }

  /// Says `text` in a bar at the foot of the screen, as the app says a thing
  /// is done, with `action` if given.
  @override
  void say(String text, {SnackBarAction? action}) {
    if (!this.mounted) return;
    const inset = LxRadius.r400 - LxRadius.r200;
    noticeSender(this.context)(
      SnackBar(
        content: Text(text),
        action: action,
        // It goes in a while, as the app's others do, though it has an
        // action; but stays for a screen reader's user to reach it.
        persist:
            action != null && MediaQuery.accessibleNavigationOf(this.context),
        width: isDesktop ? 280 : null,
        // In a dialog, its corners sit within the dialog's, which are
        // rounder; a desktop's, narrower, sits clear of them.
        margin: this.widget.inDialog && !isDesktop
            ? const EdgeInsets.fromLTRB(inset, Space.s100, inset, inset)
            : null,
      ),
      replace: true,
    );
  }

  /// Picks files and uploads them into the folder shown, listed as
  /// `listing`.
  Future<void> upload(String home, ListedFolderState listing) async {
    final folder = this.shownPath;
    final chosen = await this.widget.pickFiles();
    if (chosen.isEmpty) return;
    await this.store.transfers.upload(home, folder, chosen, listing.entries);
  }

  /// Uploads the files dropped into `folder`, listed as `listing`, and says
  /// a folder among them isn't.
  void drop(
    String home,
    String folder,
    ListedFolderState listing,
    Dropped dropped,
  ) {
    final (:files, :folders) = dropped;
    if (folders.isNotEmpty) {
      this.setState(
        () => this.problem = "Only files upload here, not folders.",
      );
    }
    if (files.isEmpty) return;
    unawaited(
      this.store.transfers.upload(home, folder, files, listing.entries),
    );
  }

  /// Makes a folder of the name asked, or renames `entry` to it.
  Future<void> name({FileEntryView? entry}) async {
    final name = await _askName(
      this.context,
      title: entry == null ? "New folder" : "New name for ${entry.name}",
      value: entry?.name ?? "",
      action: entry == null ? "Make" : "Rename",
    );
    if (name == null || !this.mounted) return;
    if (badName(name) case final why?) {
      return this.setState(() => this.problem = why);
    }
    final folder = this.shownPath;
    final to = childPath(folder, name);
    await this.change(
      (calls, home) => entry == null
          ? calls.makeFolder(home: home, path: to)
          : calls.renameFile(
              home: home,
              from: childPath(folder, entry.name),
              to: to,
            ),
    );
  }

  /// Moves `entry` to the Trash where the folder trashes, and says so, with
  /// Undo, which puts it back; elsewhere deletes it for good, once the user
  /// confirms.
  Future<void> delete(FileEntryView entry) async {
    final recursive = entry.kind == FileKind.dir;
    final path = childPath(this.shownPath, entry.name);
    if (this.home?.files.folder?.trashes ?? false) {
      return this.change((calls, from) async {
        final trashed = await calls.trashFile(home: from, path: path);
        final undo = SnackBarAction(
          label: "Undo",
          // On the home it went from, though another may show by then.
          onPressed: () => unawaited(
            this.change(
              (calls, home) => calls.restoreTrash(home: home, id: trashed.id),
              home: from,
            ),
          ),
        );
        this.say("Moved ${entry.name} to the Trash", action: undo);
      });
    }
    final confirmed = await confirmForGood(
      this.context,
      title: recursive
          ? "Delete ${entry.name} and everything in it?"
          : "Delete ${entry.name}?",
      body: "Deleting can't be undone.",
      action: "Delete",
    );
    if (!confirmed || !this.mounted) return;
    await this.change(
      (calls, home) =>
          calls.removeFile(home: home, path: path, recursive: recursive),
    );
  }

  /// Puts `entry` back from `home`'s Trash, and says where it went, as the
  /// home renames it if its name is taken there.
  Future<void> putBack(HomeView home, TrashEntryView entry) =>
      this.change((calls, id) async {
        final path = await calls.restoreTrash(home: id, id: entry.id);
        this.say("Put back as ${trailText(home.name, path)}");
      }, home: home.id);

  /// Deletes `entry` from the Trash for good, once the user confirms.
  Future<void> deleteForGood(TrashEntryView entry) async {
    final confirmed = await confirmForGood(
      this.context,
      title: "Delete ${entry.name} for good?",
      body: "Deleting can't be undone.",
      action: "Delete",
    );
    if (!confirmed || !this.mounted) return;
    await this.change(
      (calls, home) => calls.deleteTrash(home: home, id: entry.id),
    );
  }

  /// Deletes all that is in the Trash for good, once the user confirms.
  Future<void> emptyTrash() async {
    final confirmed = await confirmForGood(
      this.context,
      title: "Empty the Trash?",
      body: "Everything in the Trash is deleted for good.",
      action: "Empty Trash",
    );
    if (!confirmed || !this.mounted) return;
    await this.change((calls, home) => calls.emptyTrash(home: home));
  }

  Future<void> share(String home, String path) async {
    final confirmed = await showDialog<bool>(
      context: this.context,
      builder: (context) => AppAlertDialog(
        title: Text("Share ${baseName(path)}?"),
        content: DialogWords(
          "Anyone with the link can read this copy.",
          color: LxPalette.of(context).fgSecondary,
        ),
        actions: [
          TextButton(
            autofocus: true,
            onPressed: () => Navigator.pop(context, false),
            child: const Text("Cancel"),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text("Share"),
          ),
        ],
      ),
    );
    if (confirmed != true || !this.mounted) return;
    // The result appears above the listing, even for a file far down.
    this.setState(() => this.scroller = GlobalKey());
    this.store.dispatch(ShareFileIntent(home: home, path: path));
  }

  void download(String home, String path, int size, {Uint8List? data}) =>
      unawaited(this.store.transfers.download(home, path, size, data: data));

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final background = this.widget.inDialog ? p.surface : p.background;
    final inside = this.widget.inside;
    Widget page({required bool narrow}) => ListenableBuilder(
      listenable: Listenable.merge([
        this.store.homes,
        this.store.credits,
        this.edit,
      ]),
      builder: (context, _) {
        final home = this.home;
        final notice = home == null
            ? null
            : filesNotice(home, this.store.readCredit);
        // The folder's listing shows, not a file or the Trash in its place.
        final listShown = this.open == null && this.trash == null;
        // What shows as this device has it, while what the home has isn't
        // known. The Trash has no copy.
        final copy = this.trash != null
            ? null
            : this.open == null
            ? home?.files.folder?.copy
            : home?.files.file?.copy;
        final listing = switch (home?.files.folder?.state) {
          final ListedFolderState listed => listed,
          LoadingFolderState() => this.kept,
          _ => null,
        };
        final folder = this.shownPath;
        final callable =
            home != null &&
            home.files.changesFiles &&
            notice == null &&
            listShown &&
            listing != null;
        // A computer may share the folder to read only.
        final changeable = callable && !listing.readOnly;
        final atTop = listShown && folder.isEmpty;
        final hiddenCount = listShown
            ? listing?.entries.where((entry) => entry.hidden).length ?? 0
            : 0;

        // A dialog closes at once, on Escape or a tap outside it, but for an
        // edit, which they cancel first.
        final inDialog = this.widget.inDialog;
        final extras = this.extras(
          narrow: narrow,
          refresh: home != null && notice == null,
          hidden: hiddenCount,
          // As the changes, only while the home can be asked.
          trash:
              listShown &&
              home != null &&
              home.files.changesFiles &&
              home.files.hasTrash &&
              notice == null,
        );
        final picker =
            !inside && home != null && this.store.homes.value.length > 1
            ? _HomePicker(
                homes: this.store.homes.value,
                home: home,
                onPick: this.pickHome,
              )
            : null;
        // A narrow header too full for both puts the picker on its own row.
        final below =
            picker != null &&
            narrow &&
            !_Title.fits(
              context,
              picker,
              actions: (changeable ? 2 : 0) + extras.length,
            );
        return PopScope(
          canPop: inside || (inDialog ? !this.edit.editing : atTop),
          onPopInvokedWithResult: (didPop, _) {
            if (didPop || inside) return;
            unawaited(inDialog ? this.cancelEdit() : this.up());
          },
          child: Scaffold(
            backgroundColor: background,
            primary: !inside,
            appBar: AppBar(
              primary: !inside,
              backgroundColor: background,
              titleSpacing: inside ? Space.s400 : null,
              title: picker != null && !below
                  ? _Title(picker: picker)
                  : const Text("Files"),
              bottom: below ? _PickerRow(picker: picker) : null,
              automaticallyImplyLeading: false,
              leading: inside
                  ? null
                  : IconButton(
                      tooltip: "Close",
                      onPressed: () => unawaited(this.close()),
                      // As a page too: it leaves from any folder, where a
                      // page's usual arrow would read as the way up.
                      icon: const Icon(LxIcons.close),
                    ),
              actions: [
                if (changeable) ...[
                  IconButton(
                    tooltip: "New folder",
                    onPressed: () => unawaited(this.name()),
                    icon: const Icon(LxIcons.newFolder),
                  ),
                  IconButton(
                    tooltip: "Upload",
                    onPressed: () => unawaited(this.upload(home.id, listing)),
                    icon: const Icon(LxIcons.upload),
                  ),
                ],
                ...extras,
                const SizedBox(width: _actionsEnd),
              ],
            ),
            body: FileDrop(
              enabled: changeable,
              onDrop: (dropped) =>
                  this.drop(home!.id, folder, listing!, dropped),
              builder: (context, dragging, child) => CustomPaint(
                foregroundPainter: dragging
                    ? DashedOutline(
                        color: Theme.of(context).colorScheme.primary,
                        radius: LxRadius.r300,
                      )
                    : null,
                child: child,
              ),
              child: this.barred(
                context,
                home: home,
                notice: notice,
                copy: copy,
                child: this.selectable(
                  CustomScrollView(
                    key: this.scroller,
                    slivers: home == null
                        ? [_listed(this.noHome(context))]
                        : this.sections(
                            context,
                            home: home,
                            notice: notice,
                            copy: copy,
                            listing: listing,
                            callable: callable,
                            changeable: changeable,
                            background: background,
                          ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
    // Inside another page, the window's width says nothing of this one's.
    final sized = inside
        ? LayoutBuilder(
            builder: (context, room) => page(
              narrow:
                  room.maxWidth <
                  MediaQuery.textScalerOf(context).scale(16) * 35,
            ),
          )
        : page(narrow: MediaQuery.sizeOf(context).width < LxBreakpoints.wide);
    return this.keyed(sized);
  }

  /// The header's controls after the changes: Refresh, with `refresh`;
  /// what shows or hides the folder's `hidden` entries, if any; and the
  /// Trash, with `trash`. A `narrow` header keeps its width for the title, so
  /// there two or more share a menu, and one alone is a button.
  List<Widget> extras({
    required bool narrow,
    required bool refresh,
    required int hidden,
    required bool trash,
  }) {
    final show = "Show hidden ($hidden)";
    const hide = "Hide hidden";
    final icon = this.showHidden ? LxIcons.visibilityOff : LxIcons.visibility;
    void toggle() => this.setState(() => this.showHidden = !this.showHidden);

    if (narrow) {
      final items = [
        if (refresh) MoreMenuItem(LxIcons.regenerate, "Refresh", this.refresh),
        if (hidden > 0)
          MoreMenuItem(icon, this.showHidden ? hide : show, toggle),
        if (trash) MoreMenuItem(LxIcons.delete, "Trash", this.openTrash),
      ];
      return switch (items) {
        [] => const [],
        [final item] => [
          IconButton(
            tooltip: item.label,
            onPressed: item.onSelected,
            icon: Icon(item.icon),
          ),
        ],
        _ => [MoreMenu(tooltip: "More", items: items)],
      };
    }
    // Closer than a button's usual, so a dialog's title keeps its room.
    final labelled = TextButton.styleFrom(
      padding: const EdgeInsets.symmetric(horizontal: Space.s200),
    );
    return [
      if (hidden > 0)
        TextButton.icon(
          onPressed: toggle,
          style: labelled,
          icon: Icon(icon),
          // As wide as the wider label, so that a press moves no button.
          label: IndexedStack(
            index: this.showHidden ? 1 : 0,
            children: [Text(show), const Text(hide)],
          ),
        ),
      if (trash)
        TextButton.icon(
          onPressed: this.openTrash,
          style: labelled,
          icon: const Icon(LxIcons.delete),
          label: const Text("Trash"),
        ),
      if (refresh)
        IconButton(
          tooltip: "Refresh",
          onPressed: this.refresh,
          icon: const Icon(LxIcons.regenerate),
        ),
    ];
  }

  /// No such home, or none yet.
  List<Widget> noHome(BuildContext context) {
    final p = LxPalette.of(context);
    final newChats =
        this.store.selectedHome ?? this.store.homes.value.firstOrNull;
    final style = Fonts.fontUI.copyWith(color: p.fgSecondary);
    if (newChats == null) return [Text("Loading your homes", style: style)];
    return [
      Text("There's no such home.", style: style),
      Align(
        alignment: Alignment.centerLeft,
        child: TextButton(
          onPressed: () => unawaited(this.pickHome(null)),
          style: TextButton.styleFrom(padding: EdgeInsets.zero),
          child: Text("See ${newChats.name}'s files"),
        ),
      ),
    ];
  }

  /// `page`, whose keys are an edit's first. It has a focus scope of its own,
  /// so that they are where the focus is on nothing in it, too.
  Widget keyed(Widget page) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: this.onKey,
    child: FocusScope(node: this.scope, child: page),
  );

  /// Whether the open file's text shows in a [FileText].
  bool get fieldShown {
    final open = this.open;
    return this.edit.editing ||
        (open != null && inField(this.read?.state, open.name));
  }

  /// An open file's text can be selected and copied, as a reply's can, in
  /// one selection across its pieces, but for one in a field, which has its
  /// own. A folder's listing is left as it is.
  Widget selectable(Widget child) => this.open == null || this.fieldShown
      ? child
      : MessageSelection(actions: const [], child: child);

  /// Whether the open file shows as text or is edited, while `notice` says
  /// why its home can't be asked, if it can't, and it may have a `copy`: then
  /// no bar may come above the text and move it.
  bool asText(FilesNotice? notice, CopyView? copy) {
    if (this.edit.editing) return true;
    final open = this.open;
    return open != null &&
        (notice == null || copy != null) &&
        this.read?.state is TextFileState &&
        isEditable(open.name);
  }

  /// `child`, which scrolls, with what there is to say of an open text and
  /// its `home` in bars over its bottom.
  Widget barred(
    BuildContext context, {
    required HomeView? home,
    required FilesNotice? notice,
    required CopyView? copy,
    required Widget child,
  }) {
    final under = home != null && this.asText(notice, copy);
    final newer = under ? home.files.file?.newer : null;
    final note = !under
        ? null
        : copy == null
        ? notice
        : copyNotice(home, this.store.readCredit, copy.matchedAt);
    return Stack(
      children: [
        Positioned.fill(child: child),
        if (newer != null || note != null)
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: _Measured(
              onHeight: this.keepRoom,
              child: SafeArea(
                top: false,
                // A dialog sits clear of the window's insets.
                bottom: !this.widget.inDialog,
                minimum: const EdgeInsets.fromLTRB(
                  Space.s400,
                  0,
                  Space.s400,
                  Space.s400,
                ),
                // A press here leaves the text its focus.
                child: TextFieldTapRegion(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: Space.s200,
                    children: [
                      if (newer != null)
                        _Raised(
                          // A warning has its own edge.
                          edge: newer != Newer.gone,
                          child: _NewerBar(
                            newer: newer,
                            onShow: () => unawaited(this.showNew()),
                          ),
                        ),
                      if (note != null)
                        _Raised(child: this.homeNote(context, home!, note)),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }

  /// Why `home` can't be asked, or when a copy is from, and what mends it.
  Widget homeNote(BuildContext context, HomeView home, FilesNotice notice) =>
      _Notice(
        icon: home.kind == HomeKind.cloud ? LxIcons.cloud : LxIcons.laptop,
        title: notice.title,
        text: notice.text,
        action: switch (notice.action) {
          NoticeAction.wake => OutlinedButton(
            onPressed: () => this.store.dispatch(WakeIntent(home: home.id)),
            style: smallOutlined(),
            child: Text(notice.wakeLabel ?? "Wake now"),
          ),
          NoticeAction.credits => TextButton(
            onPressed: () => unawaited(openCredits(context, this.store)),
            style: TextButton.styleFrom(padding: EdgeInsets.zero),
            child: const Text("See your credit"),
          ),
          NoticeAction.pair when !this.edit.editing => OutlinedButton(
            onPressed: () =>
                unawaited(showPairDialog(context, this.store, home.id)),
            style: smallOutlined(),
            child: const Text("Pair this device"),
          ),
          NoticeAction.pair || null => null,
        },
      );

  Widget shareResult(HomeView home, FileShareView result) {
    final dismiss = TextButton(
      onPressed: () => this.setState(() => this.store.dismissShare(home.id)),
      child: const Text("Dismiss"),
    );
    switch (result) {
      case SharingFileShareView(:final path):
        return Row(
          children: [
            const Spinner(),
            const SizedBox(width: Space.s200),
            Expanded(child: Text("Sharing ${baseName(path)}…")),
          ],
        );
      case FailedFileShareView(:final why):
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [ErrorLine(why), dismiss],
        );
      case SharedFileShareView(:final id):
        return ValueListenableBuilder(
          valueListenable: this.store.session,
          builder: (context, session, _) {
            final links = sharedLinks(session);
            final share = links?.where((s) => s.id == id).firstOrNull;
            if (share == null) return const SizedBox.shrink();
            return _Notice(
              icon: LxIcons.link,
              title: "Shared ${share.fileName}",
              text: "You can stop sharing in Shared links.",
              onTap: () => openSettings(
                context,
                this.store,
                onChat: this.store.openChat,
                sharedLinks: true,
              ),
              action: Wrap(
                spacing: Space.s200,
                children: [CopyLink(share), dismiss],
              ),
            );
          },
        );
    }
  }

  /// The folder's trail, the transfers, and the folder or file, as slivers.
  /// An open file's head stays, opaque, in the page's `background`.
  List<Widget> sections(
    BuildContext context, {
    required HomeView home,
    required FilesNotice? notice,
    required CopyView? copy,
    required ListedFolderState? listing,
    required bool callable,
    required bool changeable,
    required Color background,
  }) {
    final p = LxPalette.of(context);
    final note = Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4);
    final folder = this.shownPath;
    final parts = crumbs(home.name, folder, home.files.folder?.share);
    final open = this.open;

    final asText = this.asText(notice, copy);
    final fileShown =
        this.edit.editing || (open != null && (notice == null || copy != null));

    // Over a picture, say, or a folder. Those of a text are over its bottom.
    final newer = home.files.file?.newer;
    final notes = [
      if (copy != null && !asText)
        this.homeNote(
          context,
          home,
          copyNotice(home, this.store.readCredit, copy.matchedAt),
        ),
      if (newer != null && fileShown && !asText)
        _NewerBar(newer: newer, onShow: this.readFile),
    ];

    final trail = _Trail(crumbs: parts, file: open?.name, onGo: this.go);
    // Not part of an open file's selection: only its text is.
    final above = [
      SelectionContainer.disabled(
        child: this.trash == null
            ? trail
            : _TrailBack(
                trail: trail,
                folder: parts.last.label,
                onBack: this.closeTrash,
              ),
      ),
      const SizedBox(height: Space.s300),
      SelectionContainer.disabled(
        child: TransferList(transfers: this.store.transfers),
      ),
      if (this.store.fileShare(home) case final result?)
        SelectionContainer.disabled(
          child: Semantics(
            liveRegion: true,
            child: this.shareResult(home, result),
          ),
        ),
      if (this.problem case final problem?)
        SelectionContainer.disabled(
          child: Padding(
            padding: const EdgeInsets.only(top: Space.s300),
            child: ErrorWithButton(
              message: problem,
              label: "Dismiss",
              labelStyle: Fonts.fontButton.copyWith(fontSize: Fonts.size200),
              gap: 0,
              button: (label) => TextButton(
                onPressed: () => this.setState(() => this.problem = null),
                child: label,
              ),
            ),
          ),
        ),
      for (final note in notes) ...[
        const SizedBox(height: Space.s300),
        SelectionContainer.disabled(child: note),
      ],
      // The rest of the room over an open file's head is the head's own.
      SizedBox(height: fileShown ? Space.s300 - _FileHead.room : Space.s300),
    ];
    if (open != null && fileShown) {
      return this.fileSections(
        context,
        home,
        open,
        above: above,
        asText: asText,
        back: parts.last.label,
        background: background,
      );
    }

    final List<Widget> shown;
    if (notice != null && copy == null) {
      shown = [SliverToBoxAdapter(child: this.homeNote(context, home, notice))];
    } else if (this.trash case final trash?) {
      shown = this.trashSections(context, home, trash);
    } else if (home.files.folder?.state case FailedFolderState(:final why)) {
      shown = [
        SliverToBoxAdapter(
          child: _Failed(why: why, onRetry: this.relist),
        ),
      ];
    } else if (listing == null) {
      shown = [const SliverToBoxAdapter(child: _Loading())];
    } else {
      final entries = [
        for (final entry in listing.entries)
          if (this.showHidden || !entry.hidden) entry,
      ];
      final pages = pageCount(entries.length);
      final page = min(this.pageNumber, pages);
      shown = [
        // Whether it does is known only while its session is open.
        if (!home.files.changesFiles && notice == null)
          SliverPadding(
            padding: const EdgeInsets.only(bottom: Space.s300),
            sliver: SliverToBoxAdapter(
              child: Text(
                "${home.name} needs an update before its files can be "
                "changed.",
                style: note,
              ),
            ),
          ),
        if (entries.isEmpty)
          SliverToBoxAdapter(child: Text("This folder is empty.", style: note))
        else
          _Entries(
            label: "In ${parts.last.label}",
            entries: pageEntries(entries, page),
            // What has no copy opens only from the home.
            wake: notice != null && copy != null ? home.name : null,
            callable: callable,
            changeable: changeable,
            share: notice == null && home.sharesFiles
                ? (entry) => MoreMenuItem(
                    LxIcons.link,
                    "Share",
                    home.fileShare is SharingFileShareView
                        ? null
                        : () => this.share(
                            home.id,
                            childPath(folder, entry.name),
                          ),
                  )
                : null,
            onOpen: (entry) {
              final path = childPath(folder, entry.name);
              if (entry.kind != FileKind.dir) return this.openFile(path, entry);
              this.leftAt[folder] = page;
              unawaited(this.go(path));
            },
            onDownload: (entry) => this.download(
              home.id,
              childPath(folder, entry.name),
              entry.size ?? 0,
            ),
            onRename: (entry) => unawaited(this.name(entry: entry)),
            onDelete: (entry) => unawaited(this.delete(entry)),
          ),
        if (pages > 1)
          SliverPadding(
            padding: const EdgeInsets.only(top: Space.s300),
            sliver: SliverToBoxAdapter(
              child: Builder(
                builder: (context) {
                  final glyphs = _rowGlyphs(Theme.of(context));
                  return Pager(
                    page: page,
                    count: pages,
                    start: glyphs.start,
                    end: glyphs.end,
                    onPage: (to) => this.turnTo(context, to),
                  );
                },
              ),
            ),
          ),
        if (listing.more && page == pages)
          SliverPadding(
            padding: const EdgeInsets.only(top: Space.s300),
            sliver: SliverToBoxAdapter(
              child: Text(
                "This folder holds more files than shown here.",
                style: note,
              ),
            ),
          ),
        if (home.kind == HomeKind.machine && folder.isEmpty)
          SliverPadding(
            padding: const EdgeInsets.only(top: Space.s300),
            sliver: SliverToBoxAdapter(
              child: Text(
                "${home.name} shares these folders with the agent. To share "
                "another folder, run this command on ${home.name}: lexebot "
                "folders add <folder>",
                style: note,
              ),
            ),
          ),
      ];
    }

    return [
      SliverPadding(
        padding: _pagePadding,
        sliver: SliverMainAxisGroup(
          slivers: [
            SliverList.list(children: above),
            ...shown,
          ],
        ),
      ),
    ];
  }

  /// The open file, in the list's place, under what is `above` it: its name
  /// and size, with Edit and Download if it can, what it holds as the web
  /// shows it, and the way back to the folder labelled `back`. A long text
  /// comes in pieces, for the list to lay out only those in view. Its head
  /// stays at the top over a text, if `asText`.
  List<Widget> fileSections(
    BuildContext context,
    HomeView home,
    _OpenFile open, {
    required List<Widget> above,
    required bool asText,
    required String back,
    required Color background,
  }) {
    final p = LxPalette.of(context);
    final note = Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4);
    final (read, edit) = (this.read, this.edit);
    final editing = edit.editing;
    final state = read?.state ?? const LoadingFileState();
    final name = editing ? edit.name : open.name;
    final size = switch (state) {
      _ when editing => edit.size,
      TextFileState(:final size) ||
      BinaryFileState(:final size) ||
      TooLargeFileState(:final size) => size,
      _ => open.size,
    };
    // A file larger than its home sends whole is read by ranges, from a
    // home that takes them, or from this device's copy, which the core
    // reads in the home's place.
    final ranges = home.files.changesFiles || home.files.file?.copy != null;
    final download = switch (state) {
      // Unseen, it keeps its room.
      _ when editing => () {},
      TextFileState(:final text) => () => this.download(
        home.id,
        open.path,
        size ?? 0,
        data: utf8.encode(text),
      ),
      BinaryFileState(:final data) => () => this.download(
        home.id,
        open.path,
        data.length,
        data: data,
      ),
      TooLargeFileState(:final size) when ranges => () => this.download(
        home.id,
        open.path,
        size,
      ),
      _ => null,
    };
    // A desktop opens a PDF in its own viewer. A phone's Download hands it
    // to the share sheet, where another app opens it.
    final Uint8List Function()? pdf = switch (state) {
      _ when !isDesktop || !isPdf(name) => null,
      BinaryFileState(:final data) => () => data,
      // A PDF of ASCII alone reads as text.
      TextFileState(:final text) => () => utf8.encode(text),
      _ => null,
    };
    // A note about the file isn't part of its selection; only its text is.
    Widget words(String text) =>
        SelectionContainer.disabled(child: Text(text, style: note));
    Widget picture({Uint8List? data}) => FilePicture(
      key: ValueKey(open.path),
      calls: this.store.fileCalls,
      home: home.id,
      path: open.path,
      size: data?.length ?? size ?? 0,
      data: data,
    );

    final file = home.files.file;
    final canEdit =
        file != null &&
        file.editable &&
        file.version != null &&
        state is TextFileState &&
        state.size <= maxEdit &&
        isEditable(name);

    final bytes = read?.picture;
    List<Widget> shown() => switch (state) {
      LoadingFileState() => [
        const SelectionContainer.disabled(child: _Loading()),
      ],
      FailedFileState(:final why) => [
        SelectionContainer.disabled(
          child: _Failed(why: why, onRetry: this.readFile),
        ),
      ],
      _ when bytes != null => [picture(data: bytes)],
      _ when pdf != null => [
        words("Open PDF shows the file in your computer's own viewer."),
      ],
      TextFileState(:final markdown?) => _markdownPieces(
        markdown,
        roomyTables: isCsv(name),
      ),
      TextFileState() => _textPieces(read?.pieces ?? const []),
      BinaryFileState() => [
        words(
          "This file isn't text, so it can't be shown here. Download the "
          "file, then open the downloaded copy.",
        ),
      ],
      TooLargeFileState(:final size) when !ranges => [
        words(
          "This file is ${formatBytes(size)}, too large to show or download "
          "here. Ask lexe.bot about the file in a chat.",
        ),
      ],
      TooLargeFileState() when isPicture(name) => [picture()],
      TooLargeFileState(:final size) => [
        words(
          "This file is ${formatBytes(size)}, too large to show here. "
          "Download the file, then open the downloaded copy.",
        ),
      ],
    };

    // A press in the head leaves the text its focus.
    final head = TextFieldTapRegion(
      child: ColoredBox(
        key: this.head,
        color: background,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: Space.s400,
            vertical: _FileHead.room,
          ),
          child: SelectionContainer.disabled(
            child: Focus(
              focusNode: this.headFocus,
              includeSemantics: false,
              child: _FileHead(
                name: name,
                size: size,
                edit: edit,
                editButton: this.editButton,
                deaf: this.switched?.isActive ?? false,
                downloadDeaf: this.landed?.isActive ?? false,
                onOpen: pdf == null
                    ? null
                    : () => unawaited(this.showPdf(name, pdf())),
                onEdit: canEdit || editing ? () => this.startEdit(home) : null,
                onCancel: () => unawaited(this.cancelEdit()),
                onDownload: download,
              ),
            ),
          ),
        ),
      ),
    );

    return [
      SliverPadding(
        padding: _pagePadding.copyWith(bottom: 0),
        sliver: SliverList.list(children: above),
      ),
      // One of the viewport's own slivers, as only those does it keep clear
      // of as it brings a caret into view.
      if (asText)
        SliverLayoutBuilder(
          builder: (context, constraints) => PinnedHeaderSliver(
            child: _Underlined(on: constraints.scrollOffset > 0, child: head),
          ),
        )
      else
        SliverToBoxAdapter(child: head),
      SliverPadding(
        padding: const EdgeInsets.fromLTRB(
          Space.s400,
          Space.s300 - _FileHead.room,
          Space.s400,
          Space.s300,
        ),
        sliver: this.fieldShown
            ? SliverToBoxAdapter(
                child: FileText(
                  key: this.text,
                  edit: edit,
                  clear: this.barRoom + Space.s600,
                ),
              )
            : SliverList.list(children: shown()),
      ),
      SliverPadding(
        padding: _pagePadding.copyWith(
          top: 0,
          bottom: _pagePadding.bottom + this.barRoom,
        ),
        sliver: SliverToBoxAdapter(
          child: SelectionContainer.disabled(
            child: Align(
              alignment: Alignment.centerLeft,
              child: TextButton.icon(
                onPressed: () => unawaited(this.up()),
                style: TextButton.styleFrom(padding: EdgeInsets.zero),
                icon: const Icon(LxIcons.chevronLeft, size: 18),
                label: Text("Back to $back"),
              ),
            ),
          ),
        ),
      ),
    ];
  }

  /// The Trash, in the list's place: its head, then each entry, with a menu
  /// that puts it back or deletes it for good. While it's listed again, it
  /// shows as it was.
  List<Widget> trashSections(
    BuildContext context,
    HomeView home,
    _Trash trash,
  ) {
    final p = LxPalette.of(context);
    final note = Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4);
    final state = home.files.trash;
    final entries = switch (state) {
      ListedTrashState(:final entries) => entries,
      LoadingTrashState() || null => trash.kept,
      FailedTrashState() => null,
    };
    return [
      SliverToBoxAdapter(
        child: _TrashHead(
          onEmpty: entries?.isNotEmpty ?? false
              ? () => unawaited(this.emptyTrash())
              : null,
        ),
      ),
      const SliverToBoxAdapter(child: SizedBox(height: Space.s400)),
      switch ((state, entries)) {
        (FailedTrashState(:final why), _) => SliverToBoxAdapter(
          child: _Failed(why: why, onRetry: this.listTrash),
        ),
        (_, null) => const SliverToBoxAdapter(child: _Loading()),
        (_, []) => SliverToBoxAdapter(
          child: Text("The Trash is empty.", style: note),
        ),
        (_, final entries?) => _TrashEntries(
          home: home.name,
          entries: entries,
          onPutBack: (entry) => unawaited(this.putBack(home, entry)),
          onDelete: (entry) => unawaited(this.deleteForGood(entry)),
        ),
      },
    ];
  }
}

/// What the page keeps free round what it shows.
const _pagePadding = EdgeInsets.fromLTRB(
  Space.s400,
  Space.s100,
  Space.s400,
  Space.s600,
);

/// `children`, as all that the page shows.
Widget _listed(List<Widget> children) => SliverPadding(
  padding: _pagePadding,
  sliver: SliverList.list(children: children),
);

/// `child`, with a line under it while `on`, which takes no room.
class _Underlined extends StatelessWidget {
  const _Underlined({required this.on, required this.child});

  final bool on;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    position: DecorationPosition.foreground,
    decoration: BoxDecoration(
      border: this.on
          ? Border(bottom: BorderSide(color: LxPalette.of(context).border))
          : null,
    ),
    child: this.child,
  );
}

/// `child`, a bar over a text: opaque, with a shadow, and an `edge` unless it
/// has one, so that it stands out from the text.
class _Raised extends StatelessWidget {
  const _Raised({this.edge = true, required this.child});

  final bool edge;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final radius = BorderRadius.circular(LxRadius.r300);
    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: radius,
        boxShadow: const [
          BoxShadow(
            color: Color(0x29000000),
            blurRadius: 16,
            offset: Offset(0, 4),
          ),
        ],
      ),
      foregroundDecoration: BoxDecoration(
        borderRadius: radius,
        border: this.edge ? Border.all(color: p.border) : null,
      ),
      child: this.child,
    );
  }
}

/// `child`, whose height `onHeight` hears after each frame that changed it.
class _Measured extends SingleChildRenderObjectWidget {
  const _Measured({required this.onHeight, required super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderMeasured(this.onHeight);

  @override
  void updateRenderObject(BuildContext context, _RenderMeasured renderObject) =>
      renderObject.onHeight = this.onHeight;
}

class _RenderMeasured extends RenderProxyBox {
  _RenderMeasured(this.onHeight);

  ValueChanged<double> onHeight;
  double? told;

  @override
  void performLayout() {
    super.performLayout();
    final height = this.size.height;
    if (height == this.told) return;
    this.told = height;
    WidgetsBinding.instance.addPostFrameCallback((_) => this.onHeight(height));
  }
}

/// The way back to the folder labelled `folder`, in the place of its
/// `trail`, as a link of it: the trail keeps its room, unseen, so that
/// nothing moves as the Trash opens.
class _TrailBack extends StatelessWidget {
  const _TrailBack({
    required this.trail,
    required this.folder,
    required this.onBack,
  });

  final Widget trail;
  final String folder;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Stack(
      alignment: AlignmentDirectional.centerStart,
      children: [
        Visibility.maintain(visible: false, child: this.trail),
        TextButton.icon(
          onPressed: this.onBack,
          style: TextButton.styleFrom(
            foregroundColor: p.link,
            minimumSize: Size.zero,
            padding: EdgeInsets.zero,
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            textStyle: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
          ),
          icon: const Icon(LxIcons.chevronLeft, size: 16),
          label: Text("Back to ${this.folder}"),
        ),
      ],
    );
  }
}

/// A text file's `pieces`, shown as one box.
List<Widget> _textPieces(List<String> pieces) => [
  for (final (i, piece) in pieces.indexed)
    _TextPiece(piece, first: i == 0, last: i == pieces.length - 1),
];

/// A markdown file's `blocks` in runs, each its own [Markdown], for the
/// list to lay out only those in view, spaced as one would space them.
List<Widget> _markdownPieces(
  List<MdBlock> blocks, {
  required bool roomyTables,
}) {
  // A footnote's number finds its note, which the core puts last, only within
  // its own [Markdown], so a file with notes is one run.
  final run = blocks.lastOrNull is FootnotesMdBlock ? blocks.length : 64;
  return [
    for (var start = 0; start < blocks.length; start += run)
      Padding(
        padding: EdgeInsets.only(
          top: switch (blocks[start]) {
            _ when start == 0 => 0,
            HeadingMdBlock() => Space.s500,
            _ => Space.s300,
          },
        ),
        child: Markdown(
          blocks: blocks.sublist(start, min(start + run, blocks.length)),
          roomyTables: roomyTables,
        ),
      ),
  ];
}

/// The page's title, "Files", with the home `picker` after it, which keeps
/// room for a few letters of the home's name: "Files" is cut first.
class _Title extends StatelessWidget {
  const _Title({required this.picker});

  final Widget picker;

  /// The least the picker takes: its padding and chevron, and a few letters.
  static const least = 80.0;

  /// Whether a page's header shows "Files" whole, and the picker whole or with
  /// a few letters, between Close and `actions` buttons.
  static bool fits(
    BuildContext context,
    _HomePicker picker, {
    required int actions,
  }) {
    final scaler = _headerScaler(context);
    final files = textWidths(
      context,
      "Files",
      style: Theme.of(context).appBarTheme.titleTextStyle,
      textScaler: scaler,
    ).line;
    final room =
        MediaQuery.sizeOf(context).width -
        MediaQuery.paddingOf(context).horizontal -
        kToolbarHeight -
        actions * kMinInteractiveDimension -
        _actionsEnd -
        2 * NavigationToolbar.kMiddleSpacing;
    return files +
            Space.s300 +
            min(picker.width(context, scaler), scaler.scale(least)) <=
        room;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => Row(
      children: [
        ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: max(0.0, constraints.maxWidth - Space.s300 - least),
          ),
          child: const Text(
            "Files",
            maxLines: 1,
            softWrap: false,
            overflow: TextOverflow.ellipsis,
          ),
        ),
        const SizedBox(width: Space.s300),
        Flexible(child: this.picker),
      ],
    ),
  );
}

/// After the header's last button.
const _actionsEnd = Space.s100;

/// The text size of a header, which an app bar holds to this much more than
/// standard.
TextScaler _headerScaler(BuildContext context) =>
    MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.34);

/// The home `picker` on a row of its own, under the header's title and buttons
/// and in the title's text size.
class _PickerRow extends StatelessWidget implements PreferredSizeWidget {
  const _PickerRow({required this.picker});

  final Widget picker;

  @override
  Size get preferredSize => const Size.fromHeight(kMinInteractiveDimension);

  @override
  Widget build(BuildContext context) => MediaQuery(
    data: MediaQuery.of(context).copyWith(textScaler: _headerScaler(context)),
    child: SizedBox(
      height: this.preferredSize.height,
      // The name starts where the page's content does.
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Space.s400 - _HomePicker.inset,
        ),
        child: Align(
          alignment: AlignmentDirectional.centerStart,
          child: this.picker,
        ),
      ),
    ),
  );
}

/// The home whose files show, picked among `homes`.
class _HomePicker extends StatelessWidget {
  const _HomePicker({
    required this.homes,
    required this.home,
    required this.onPick,
  });

  final List<HomeView> homes;
  final HomeView home;
  final ValueChanged<String> onPick;

  /// On each side of what it draws.
  static const inset = Space.s200;
  static const _chevron = 20.0;

  /// How wide it is with the home's name whole.
  double width(BuildContext context, TextScaler scaler) =>
      textWidths(
        context,
        this.home.name,
        style: Fonts.fontUI,
        textScaler: scaler,
      ).line +
      _chevron +
      2 * inset;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return PopupMenuButton<String>(
      tooltip: "Home",
      initialValue: this.home.id,
      position: PopupMenuPosition.under,
      onSelected: this.onPick,
      itemBuilder: (context) => [
        for (final home in this.homes)
          PopupMenuItem(value: home.id, child: Text(home.name)),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: inset,
          vertical: Space.s100,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text(
                this.home.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Fonts.fontUI.copyWith(color: p.fgSecondary),
              ),
            ),
            Icon(LxIcons.chevronDown, size: _chevron, color: p.fgSecondary),
          ],
        ),
      ),
    );
  }
}

/// The folder's path, as a trail up: the agent's working directory by the
/// home's name, the root for an absolute path, then each folder; and the
/// file open, if one is. On a computer, the home's name stands for the list
/// of the folders it shares, and the one that holds the folder is a part
/// whole. Each part but the last goes there.
class _Trail extends StatelessWidget {
  const _Trail({required this.crumbs, required this.file, required this.onGo});

  final List<Crumb> crumbs;
  final String? file;
  final ValueChanged<String> onGo;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final here = Fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontVariations: [Fonts.weightSemiBold],
    );
    final separator = ExcludeSemantics(
      child: Text("›", style: here.copyWith(color: p.fgTertiary)),
    );
    final last = this.file == null ? this.crumbs.length - 1 : null;
    return Semantics(
      label: "Folder path",
      container: true,
      child: Wrap(
        spacing: Space.s100,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (final (i, crumb) in this.crumbs.indexed) ...[
            if (i > 0) separator,
            if (i == last)
              Text(crumb.label, style: here)
            else
              TextButton(
                onPressed: () => this.onGo(crumb.path),
                style: TextButton.styleFrom(
                  foregroundColor: p.link,
                  minimumSize: const Size(0, 36),
                  padding: const EdgeInsets.symmetric(horizontal: Space.s100),
                  textStyle: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
                ),
                child: Text(crumb.label),
              ),
          ],
          if (this.file case final file?) ...[
            separator,
            Text(file, style: here),
          ],
        ],
      ),
    );
  }
}

/// A folder's entries, as a sliver that lays out only those in view: each
/// folder and file opens on a tap, but with `wake`, one this device has no
/// copy of is greyed out until that home wakes; and with `callable`, its
/// menu downloads a file. Sharing is independent of permission to edit.
class _Entries extends StatelessWidget {
  const _Entries({
    required this.label,
    required this.entries,
    required this.wake,
    required this.callable,
    required this.changeable,
    required this.onOpen,
    required this.onDownload,
    required this.share,
    required this.onRename,
    required this.onDelete,
  });

  /// What the list is, for a screen reader.
  final String label;
  final List<FileEntryView> entries;

  /// The name of the home out of reach, while the folder shows from its
  /// copy.
  final String? wake;
  final bool callable;
  final bool changeable;
  final ValueChanged<FileEntryView> onOpen;
  final ValueChanged<FileEntryView> onDownload;
  final MoreMenuItem Function(FileEntryView)? share;
  final ValueChanged<FileEntryView> onRename;
  final ValueChanged<FileEntryView> onDelete;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final detail = _detail(context);
    final lines = _nameLines(context);
    final nameStyle = Theme.of(context).listTileTheme.titleTextStyle;
    return SliverSemantics(
      label: this.label,
      container: true,
      sliver: SliverLayoutBuilder(
        builder: (context, room) => SliverList.builder(
          itemCount: this.entries.length,
          itemBuilder: (context, i) {
            final entry = this.entries[i];
            final unkept =
                this.wake != null &&
                !entry.kept &&
                entry.kind != FileKind.other;
            final nameColor = unkept || entry.kind == FileKind.other
                ? p.fgSecondary
                : p.foreground;
            final hasMenu =
                this.changeable ||
                (entry.kind == FileKind.file &&
                    (this.callable || this.share != null));
            final size = switch (entry.size) {
              final size? => formatBytes(size),
              null => null,
            };
            // Large text puts the size under a name that it would cut.
            final under =
                size != null &&
                lines > 1 &&
                _nameStart +
                        textWidths(context, entry.name, style: nameStyle).line +
                        _nameGap +
                        textWidths(context, size, style: detail).line +
                        (hasMenu ? kMinInteractiveDimension : 0) +
                        _rowPadding.right >
                    room.crossAxisExtent;
            final about = [
              if (under) size,
              if (entry.kind == FileKind.other) "Can't be opened here",
            ];
            return _RowBox(
              first: i == 0,
              last: i == this.entries.length - 1,
              child: ListTile(
                key: ValueKey(entry.name),
                onTap: entry.kind == FileKind.other || unkept
                    ? null
                    : () => this.onOpen(entry),
                contentPadding: _rowPadding,
                leading: Icon(
                  entry.kind == FileKind.dir ? LxIcons.folder : LxIcons.file,
                  size: 20,
                  color: unkept ? p.fgTertiary : p.fgSecondary,
                ),
                title: Text(
                  entry.name,
                  semanticsLabel: unkept
                      ? "${entry.name}. Wake ${this.wake} to open the file."
                      : null,
                  maxLines: lines,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: nameColor),
                ),
                subtitle: about.isEmpty
                    ? null
                    : Text(about.join(" · "), style: detail),
                trailing: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (size != null && !under) Text(size, style: detail),
                    if (hasMenu)
                      MoreMenu(
                        tooltip: "More for ${entry.name}",
                        color: p.fgSecondary,
                        items: [
                          if (entry.kind == FileKind.file && this.callable)
                            MoreMenuItem(
                              LxIcons.download,
                              "Download",
                              () => this.onDownload(entry),
                            ),
                          if (entry.kind == FileKind.file)
                            ?this.share?.call(entry),
                          if (this.changeable) ...[
                            MoreMenuItem(
                              LxIcons.edit,
                              "Rename",
                              () => this.onRename(entry),
                            ),
                            MoreMenuItem(
                              LxIcons.delete,
                              "Delete",
                              () => this.onDelete(entry),
                              destructive: true,
                            ),
                          ],
                        ],
                      ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

/// What is in the Trash of home `home`, as a sliver laid out as a folder's
/// entries are: each with where it was and when it was deleted, and a menu
/// that puts it back or deletes it for good. None opens.
class _TrashEntries extends StatelessWidget {
  const _TrashEntries({
    required this.home,
    required this.entries,
    required this.onPutBack,
    required this.onDelete,
  });

  /// The home's name, which names its home folder.
  final String home;
  final List<TrashEntryView> entries;
  final ValueChanged<TrashEntryView> onPutBack;
  final ValueChanged<TrashEntryView> onDelete;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final detail = _detail(context);
    return SliverSemantics(
      label: "In the Trash",
      container: true,
      sliver: SliverList.builder(
        itemCount: this.entries.length,
        itemBuilder: (context, i) {
          final entry = this.entries[i];
          return _RowBox(
            first: i == 0,
            last: i == this.entries.length - 1,
            child: ListTile(
              key: ValueKey(entry.id),
              contentPadding: _rowPadding,
              // Its text as high as it needs, the same room above and below.
              minTileHeight: 0,
              minVerticalPadding: _trashRowPadding,
              leading: Icon(
                entry.folder ? LxIcons.folder : LxIcons.file,
                size: 20,
                color: p.fgSecondary,
              ),
              title: Text(
                entry.name,
                maxLines: _nameLines(context),
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: p.foreground),
              ),
              subtitle: _FromWhen(
                from: "From ${trailText(this.home, entry.from)}",
                when: "Deleted ${formatWhenAgo(entry.deletedAt)}",
                style: detail,
              ),
              trailing: MoreMenu(
                tooltip: "More for ${entry.name}",
                color: p.fgSecondary,
                items: [
                  MoreMenuItem(
                    LxIcons.putBack,
                    "Put back",
                    () => this.onPutBack(entry),
                  ),
                  MoreMenuItem(
                    LxIcons.delete,
                    "Delete for good",
                    () => this.onDelete(entry),
                    destructive: true,
                  ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }
}

/// Where an entry in the Trash was, `from`, then when it was deleted,
/// `when`: on one line, a dot between them, or else each on a line of its
/// own, and each cut to its line.
class _FromWhen extends StatelessWidget {
  const _FromWhen({required this.from, required this.when, this.style});

  final String from;
  final String when;
  final TextStyle? style;

  /// About the width of " · " in running text.
  static const gap = Space.s300;

  @override
  Widget build(BuildContext context) {
    Text line(String text) => Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: this.style,
    );
    // The dot hangs in the gap before the time, where the clip hides it
    // once the time wraps to the start of a line.
    return ClipRect(
      child: Wrap(
        spacing: gap,
        children: [
          line(this.from),
          Stack(
            clipBehavior: Clip.none,
            children: [
              line(this.when),
              PositionedDirectional(
                start: -gap,
                top: 0,
                bottom: 0,
                width: gap,
                child: ExcludeSemantics(
                  child: Center(child: Text("·", style: this.style)),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// A Trash row's room above and below its text: what a list tile of two
/// lines, 72 high, leaves around a name and a line of detail. So a row of
/// two lines is as high as one, and a row of three grows by its third.
const _trashRowPadding = 18.0;

/// The style of what a list's row says of its entry beside its name.
TextStyle _detail(BuildContext context) => Fonts.fontUI.copyWith(
  color: LxPalette.of(context).fgSecondary,
  fontSize: Fonts.size200,
  fontFeatures: [Fonts.featTabularNumbers],
);

/// How many lines an entry's name may take: one, and two in large text, where
/// a line holds only a few letters.
int _nameLines(BuildContext context) =>
    MediaQuery.textScalerOf(context).scale(Fonts.size250) > Fonts.size250
    ? 2
    : 1;

/// A list's row's padding, its menu's button at its end.
const _rowPadding = EdgeInsets.only(left: Space.s400, right: Space.s100);

/// What a list tile leaves between a name and what is beside it.
const _nameGap = 16.0;

/// How far in a name starts: past the row's border and padding, and the 24
/// that a list tile keeps for an icon.
final _nameStart = 1 + _rowPadding.left + 24 + _nameGap;

/// How far in from a list's edges its rows' glyphs are drawn, for a pager to
/// line up with. At the start, past the row's border and padding, a file's
/// 20px icon, whose shape starts 3.8/24 of its size in. At the end, the
/// menu's "…", whose shape ends 3.72/24 of its size from its end, in the
/// middle of a button 40 wide, or 48 where the theme pads tap targets.
({double start, double end}) _rowGlyphs(ThemeData theme) {
  final icon = theme.iconTheme.size ?? 24;
  final menu = theme.materialTapTargetSize == MaterialTapTargetSize.padded
      ? kMinInteractiveDimension
      : 40.0;
  return (
    start: 1 + _rowPadding.left + 20 * 3.8 / 24,
    end: 1 + _rowPadding.right + (menu - icon) / 2 + icon * 3.72 / 24,
  );
}

/// A row of a list drawn as one box: a line under it, and the box's corners
/// at its `first` and `last` rows.
class _RowBox extends StatelessWidget {
  const _RowBox({required this.first, required this.last, required this.child});

  final bool first;
  final bool last;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final side = BorderSide(color: p.border);
    const radius = Radius.circular(LxRadius.r300);
    return Container(
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.vertical(
          top: this.first ? radius : Radius.zero,
          bottom: this.last ? radius : Radius.zero,
        ),
        border: Border(
          top: this.first ? side : BorderSide.none,
          left: side,
          right: side,
          bottom: side,
        ),
      ),
      child: Material(type: MaterialType.transparency, child: this.child),
    );
  }
}

/// The Trash's head: its title, and how long it keeps what is in it, with
/// Empty Trash, which `onEmpty` does, if given: only if there's anything to
/// empty.
class _TrashHead extends StatelessWidget {
  const _TrashHead({required this.onEmpty});

  final VoidCallback? onEmpty;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                "Trash",
                style: Fonts.fontUI.copyWith(
                  color: p.foreground,
                  fontSize: Fonts.size400,
                  fontVariations: [Fonts.weightSemiBold],
                ),
              ),
              const SizedBox(height: Space.s100),
              Text(
                trashNote(),
                style: Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4),
              ),
            ],
          ),
        ),
        if (this.onEmpty case final onEmpty?) ...[
          const SizedBox(width: Space.s300),
          OutlinedButton(
            onPressed: onEmpty,
            style: smallOutlined(),
            child: const Text("Empty Trash"),
          ),
        ],
      ],
    );
  }
}

/// A bar over a home's files, in a neutral style: why they can't show, when
/// a copy is from, or that a file changed; with the `action` that follows,
/// if any.
class _Notice extends StatelessWidget {
  const _Notice({
    required this.icon,
    this.title,
    required this.text,
    required this.action,
    this.onTap,
  });

  final IconData icon;
  final String? title;
  final String text;
  final Widget? action;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final style = Fonts.fontUI.copyWith(color: p.foreground, height: 1.4);
    return Container(
      padding: const EdgeInsets.all(Space.s400),
      decoration: BoxDecoration(
        color: p.sunken,
        borderRadius: BorderRadius.circular(LxRadius.r300),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(this.icon, size: 20, color: p.fgSecondary),
          const SizedBox(width: Space.s300),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (this.title case final title?)
                  Text(
                    title,
                    style: style.copyWith(
                      fontVariations: [Fonts.weightSemiBold],
                    ),
                  ),
                if (this.onTap == null)
                  Text(this.text, style: style)
                else
                  TextButton(
                    onPressed: this.onTap,
                    style: TextButton.styleFrom(
                      padding: EdgeInsets.zero,
                      alignment: Alignment.centerLeft,
                    ),
                    child: Text(
                      this.text,
                      style: style.copyWith(color: p.link),
                    ),
                  ),
                if (this.action case final action?) ...[
                  const SizedBox(height: Space.s300),
                  action,
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// What its home has in the place of the open file: another version, which
/// `onShow` reads, as news; or nothing, as a warning.
class _NewerBar extends StatelessWidget {
  const _NewerBar({required this.newer, required this.onShow});

  final Newer newer;
  final VoidCallback onShow;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Semantics(
      liveRegion: true,
      child: switch (this.newer) {
        Newer.changed => _Notice(
          icon: LxIcons.regenerate,
          text: "This file has changed.",
          action: OutlinedButton(
            onPressed: this.onShow,
            style: smallOutlined(),
            child: const Text("Show new version"),
          ),
        ),
        Newer.gone => WarningCallout(
          child: Text(
            "This file no longer exists.",
            style: Fonts.fontUI.copyWith(color: p.foreground, height: 1.4),
          ),
        ),
      },
    );
  }
}

/// An open file's name and size, with Open PDF, Edit and Download if given;
/// and while `edit` is under way, Cancel and Save in their place. Each set of
/// buttons keeps its room while the other shows, so that the head keeps its
/// size.
class _FileHead extends StatelessWidget {
  const _FileHead({
    required this.name,
    required this.size,
    required this.edit,
    required this.editButton,
    required this.deaf,
    required this.downloadDeaf,
    required this.onOpen,
    required this.onEdit,
    required this.onCancel,
    required this.onDownload,
  });

  final String name;
  final int? size;
  final FileEdit edit;

  /// Edit's focus.
  final FocusNode editButton;

  /// Whether no button takes a press.
  final bool deaf;

  /// Whether Download takes none.
  final bool downloadDeaf;

  /// Opens a PDF in the system's viewer.
  final VoidCallback? onOpen;
  final VoidCallback? onEdit;
  final VoidCallback onCancel;
  final VoidCallback? onDownload;

  /// The part of the room over and under the head that is its own, opaque as
  /// it stays over a text.
  static const double room = Space.s200;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final size = this.size;
    final editing = this.edit.editing;
    return Wrap(
      spacing: Space.s300,
      runSpacing: Space.s200,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Text(
          this.name,
          style: Fonts.fontUI.copyWith(
            color: p.foreground,
            fontSize: Fonts.size400,
            fontVariations: [Fonts.weightSemiBold],
          ),
        ),
        if (size != null)
          Text(
            formatBytes(size),
            style: Fonts.fontUI.copyWith(color: p.fgSecondary),
          ),
        if (this.onOpen != null || this.onDownload != null)
          AbsorbPointer(
            absorbing: this.deaf,
            child: Stack(
              alignment: AlignmentDirectional.centerStart,
              children: [
                _Buttons(
                  shown: !editing,
                  children: [
                    if (this.onOpen case final onOpen?)
                      OutlinedButton(
                        onPressed: onOpen,
                        style: smallOutlined(),
                        child: const Text("Open PDF"),
                      ),
                    if (this.onEdit case final onEdit?)
                      OutlinedButton.icon(
                        focusNode: this.editButton,
                        onPressed: onEdit,
                        style: smallOutlined(),
                        icon: const _BesideLabel(
                          size: 16,
                          child: Icon(LxIcons.edit, size: 16),
                        ),
                        label: const Text("Edit"),
                      ),
                    if (this.onDownload case final onDownload?)
                      AbsorbPointer(
                        absorbing: this.downloadDeaf,
                        child: OutlinedButton.icon(
                          onPressed: onDownload,
                          style: smallOutlined(),
                          icon: const _BesideLabel(
                            size: 16,
                            child: Icon(LxIcons.download, size: 16),
                          ),
                          label: const Text("Download"),
                        ),
                      ),
                  ],
                ),
                if (this.onEdit != null)
                  _Buttons(
                    shown: editing,
                    children: [
                      OutlinedButton(
                        onPressed: this.edit.busy ? null : this.onCancel,
                        style: smallOutlined(),
                        child: const Text("Cancel"),
                      ),
                      _Save(edit: this.edit),
                    ],
                  ),
              ],
            ),
          ),
      ],
    );
  }
}

/// One of the head's sets of buttons, which keeps its room unless `shown`.
class _Buttons extends StatelessWidget {
  const _Buttons({required this.shown, required this.children});

  final bool shown;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Visibility(
    visible: this.shown,
    maintainSize: true,
    maintainAnimation: true,
    maintainState: true,
    child: Wrap(
      spacing: Space.s300,
      runSpacing: Space.s200,
      children: this.children,
    ),
  );
}

/// `child`, `size` points square, in a small button: it leaves the button's
/// height to the label beside it.
class _BesideLabel extends StatelessWidget {
  const _BesideLabel({required this.size, required this.child});

  final double size;
  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: this.size,
    height: Fonts.size100,
    child: OverflowBox(maxHeight: this.size, child: this.child),
  );
}

/// Saves `edit`'s text, or says that it saves, or waits for its home to wake:
/// as wide for each, so that Cancel stays in place.
class _Save extends StatelessWidget {
  const _Save({required this.edit});

  final FileEdit edit;

  @override
  Widget build(BuildContext context) {
    final edit = this.edit;
    final shown = edit.waking
        ? 2
        : edit.busy
        ? 1
        : 0;
    // A spinner that no one sees doesn't turn.
    Widget under(int index, String label) => Row(
      mainAxisSize: MainAxisSize.min,
      spacing: Space.s200,
      children: [
        _BesideLabel(
          size: 14,
          child: shown == index ? const Spinner() : const SizedBox.shrink(),
        ),
        Text(label),
      ],
    );
    return FilledButton(
      onPressed: edit.unsaved && !edit.busy ? edit.save : null,
      style: smallFilled(),
      child: IndexedStack(
        alignment: Alignment.center,
        index: shown,
        children: [const Text("Save"), under(1, "Saving"), under(2, "Waking")],
      ),
    );
  }
}

/// A piece of a text file, as it is, in monospace: the `first` and `last`
/// pieces round the box they share.
class _TextPiece extends StatelessWidget {
  const _TextPiece(this.text, {required this.first, required this.last});

  final String text;
  final bool first;
  final bool last;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    const radius = Radius.circular(LxRadius.r300);
    return Container(
      padding: EdgeInsets.fromLTRB(
        Space.s400,
        this.first ? Space.s400 : 0,
        Space.s400,
        this.last ? Space.s400 : 0,
      ),
      decoration: BoxDecoration(
        color: p.sunken,
        borderRadius: BorderRadius.vertical(
          top: this.first ? radius : Radius.zero,
          bottom: this.last ? radius : Radius.zero,
        ),
      ),
      child: Text(this.text, style: fileTextStyle(context)),
    );
  }
}

class _Loading extends StatelessWidget {
  const _Loading();

  @override
  Widget build(BuildContext context) => Row(
    children: [
      const Spinner(size: 16),
      const SizedBox(width: Space.s200),
      Text(
        "Loading",
        style: Fonts.fontUI.copyWith(color: LxPalette.of(context).fgSecondary),
      ),
    ],
  );
}

/// Why a folder or file failed to load, with a way to try again.
class _Failed extends StatelessWidget {
  const _Failed({required this.why, required this.onRetry});

  final String why;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      ErrorLine(this.why),
      TextButton(onPressed: this.onRetry, child: const Text("Try again")),
    ],
  );
}

/// Asks for a name, under `title`, starting from `value`. Gives it trimmed,
/// or none if cancelled, blank or still `value`.
Future<String?> _askName(
  BuildContext context, {
  required String title,
  required String value,
  required String action,
}) async {
  final named = await showDialog<String>(
    context: context,
    builder: (context) =>
        _NameDialog(title: title, value: value, action: action),
  );
  final trimmed = named?.trim();
  if (trimmed == null || trimmed.isEmpty || trimmed == value) return null;
  return trimmed;
}

/// A name's field, starting from `value` with its name selected without
/// its ending, as a file manager selects it.
class _NameDialog extends StatefulWidget {
  const _NameDialog({
    required this.title,
    required this.value,
    required this.action,
  });

  final String title;
  final String value;
  final String action;

  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final TextEditingController name;

  @override
  void initState() {
    super.initState();
    final value = this.widget.value;
    final dot = value.lastIndexOf(".");
    this.name = TextEditingController(text: value)
      ..selection = TextSelection(
        baseOffset: 0,
        extentOffset: dot > 0 ? dot : value.length,
      );
  }

  @override
  void dispose() {
    this.name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AppAlertDialog(
    title: Text(this.widget.title),
    content: SizedBox(
      width: 380,
      child: TextField(
        controller: this.name,
        autofocus: true,
        onSubmitted: (name) => Navigator.of(context).pop(name),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text("Cancel"),
      ),
      FilledButton(
        onPressed: () => Navigator.of(context).pop(this.name.text),
        style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
        child: Text(this.widget.action),
      ),
    ],
  );
}
