// Files: what is on a home's computer, read live from it while its session
// is open, with uploads, downloads, new folders, renames and deletions, and a
// cloud home's Trash.

import 'dart:async' show StreamSubscription, unawaited;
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
        FailedFileState,
        FailedFolderState,
        FailedTrashState,
        FileEntryView,
        FileKind,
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
        TextFileState,
        TooLargeFileState,
        TrashEntryView,
        WakeIntent;
import 'package:file_selector/file_selector.dart' as file_selector;
import 'package:flutter/material.dart';
import 'package:lexe_bot/date_format.dart' show formatWhenAgo;
import 'package:lexe_bot/files.dart'
    show
        Crumb,
        FilesNotice,
        NoticeAction,
        badName,
        baseName,
        childPath,
        copyNotice,
        crumbs,
        filesNotice,
        isPdf,
        isPicture,
        pageCount,
        pageEntries,
        parentPath,
        textPieces,
        trailText;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/transfers.dart' show FileCalls, openPdf;
import 'package:lexe_bot/widget/blocks.dart' show MessageSelection, formatBytes;
import 'package:lexe_bot/widget/components.dart'
    show
        ErrorLine,
        Spinner,
        WarningCallout,
        confirmForGood,
        isDesktop,
        openPage,
        smallOutlined;
import 'package:lexe_bot/widget/composer.dart' show PickFiles;
import 'package:lexe_bot/widget/drop.dart'
    show DashedOutline, Dropped, FileDrop;
import 'package:lexe_bot/widget/file_picture.dart' show FilePicture;
import 'package:lexe_bot/widget/homes.dart' show showPairDialog;
import 'package:lexe_bot/widget/markdown.dart' show Markdown;
import 'package:lexe_bot/widget/pager.dart' show Pager;
import 'package:lexe_bot/widget/transfers.dart' show TransferList;

/// Opens the files of `home`, else of the home where new chats go: a page
/// on a phone, a dialog on a wide screen. With `file`, opens that file, in
/// its folder.
Future<void> openFilesPage(
  BuildContext context,
  ClientStore store, {
  String? home,
  String? file,
}) => openPage(
  context,
  (inDialog) =>
      FilesPage(store: store, inDialog: inDialog, home: home, file: file),
);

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
/// leaves.
class FilesPage extends StatefulWidget {
  const FilesPage({
    super.key,
    required this.store,
    this.inDialog = false,
    this.pickFiles = file_selector.openFiles,
    this.home,
    this.file,
  });

  final ClientStore store;

  /// Shown in a dialog, rather than as a page.
  final bool inDialog;
  final PickFiles pickFiles;

  /// The home shown first; else the one where new chats go.
  final String? home;

  /// The path of the file shown first, read as any other: a hidden one too.
  final String? file;

  @override
  State<FilesPage> createState() => _FilesPageState();
}

/// A file open in the list's place, and its size as listed, if it was.
typedef _OpenFile = ({String path, String name, int? size});

/// An open file as its home read it, with what of it shows: a picture's
/// bytes, or else its text in pieces to lay out.
typedef _Read = ({FileState state, Uint8List? picture, List<String>? pieces});

/// The Trash, shown in the list's place, with its entries as they were,
/// shown while it's listed again.
typedef _Trash = ({List<TrashEntryView>? kept});

class _FilesPageState extends State<FilesPage> {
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

  /// Where a dialog's bars show.
  final messenger = GlobalKey<ScaffoldMessengerState>();

  /// The home and folder last asked of the client.
  (String, String)? asked;

  late final StreamSubscription<({String home, String folder})> uploads;

  ClientStore get store => this.widget.store;

  /// The home picked, or where new chats go; none if the picked one is gone.
  HomeView? get home => switch (this.picked) {
    final picked? => this.store.home(picked),
    null => this.store.selectedHome ?? this.store.homes.value.firstOrNull,
  };

  /// The folder as its home resolved it, once listed, else as asked.
  String get shownPath => this.home?.files.folder?.path ?? this.path;

  @override
  void initState() {
    super.initState();
    this.picked = this.widget.home;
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
    this.list();
    this.readFile();
  }

  @override
  void dispose() {
    if (!this.store.isClosed) this.closeFile();
    this.store.homes
      ..removeListener(this.list)
      ..removeListener(this.keepRead);
    unawaited(this.uploads.cancel());
    super.dispose();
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
  void go(String path, {int page = 1}) {
    this.leftAt.remove(path);
    this.setState(() {
      this.closeFile();
      this.trash = null;
      this.path = path;
      this.pageNumber = page;
      this.problem = null;
    });
    this.list();
  }

  /// Shows the files of home `id`, from its agent's working directory.
  void pickHome(String? id) {
    this.closeFile();
    this.picked = id;
    this.asked = null;
    this.leftAt.clear();
    this.go("");
  }

  /// Closes the file open or the Trash, or goes up a folder, to the page it
  /// was left at: from a computer's shared folder, to the list of them.
  void up() {
    if (this.open != null) return this.setState(this.closeFile);
    if (this.trash != null) return this.closeTrash();
    final share = this.home?.files.folder?.share;
    final shown = this.shownPath;
    final to = shown == share ? "" : parentPath(shown);
    this.go(to, page: this.leftAt[to] ?? 1);
  }

  /// Shows page `page` of the folder, from the top of the list that
  /// `context` is in.
  void turnTo(BuildContext context, int page) {
    this.setState(() => this.pageNumber = page);
    Scrollable.of(context).position.jumpTo(0);
  }

  /// Opens the file `entry`, at `path`, in the list's place.
  void openFile(String path, FileEntryView entry) {
    this.setState(
      () => this.open = (path: path, name: entry.name, size: entry.size),
    );
    this.readFile();
  }

  /// Asks the home for the file open, anew.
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
    this.read = null;
    if (home != null) this.store.dispatch(CloseFileIntent(home: home.id));
  }

  /// Shows the Trash in the list's place, and lists it.
  void openTrash() {
    this.setState(() {
      this.trash = (kept: null);
      this.problem = null;
    });
    this.listTrash();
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
  }

  /// Asks anew for what shows: the file open, the Trash, or the folder.
  void refresh() {
    if (this.open != null) return this.readFile();
    if (this.trash != null) return this.listTrash();
    this.relist();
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
      TextFileState(markdown: null, :final text) => (
        state: state,
        picture: null,
        pieces: textPieces(text),
      ),
      _ => (state: state, picture: null, pieces: null),
    };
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
  void say(String text, {SnackBarAction? action}) {
    if (!this.mounted) return;
    const inset = LxRadius.r400 - LxRadius.r200;
    (this.messenger.currentState ?? ScaffoldMessenger.maybeOf(this.context))
      ?..hideCurrentSnackBar()
      ..showSnackBar(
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

  void download(String home, String path, int size, {Uint8List? data}) =>
      unawaited(this.store.transfers.download(home, path, size, data: data));

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final background = this.widget.inDialog ? p.surface : p.background;
    final page = ListenableBuilder(
      listenable: Listenable.merge([this.store.homes, this.store.credits]),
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

        // A dialog closes at once, on Escape or a tap outside it.
        return PopScope(
          canPop: this.widget.inDialog || atTop,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) this.up();
          },
          child: Scaffold(
            backgroundColor: background,
            appBar: AppBar(
              backgroundColor: background,
              title: home != null && this.store.homes.value.length > 1
                  ? _Title(
                      picker: _HomePicker(
                        homes: this.store.homes.value,
                        home: home,
                        onPick: this.pickHome,
                      ),
                    )
                  : const Text("Files"),
              automaticallyImplyLeading: false,
              leading: IconButton(
                tooltip: "Close",
                onPressed: () => Navigator.of(context).pop(),
                // As a page too: it leaves from any folder, where a page's
                // usual arrow would read as the way up.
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
                ...this.extras(
                  context,
                  refresh: home != null && notice == null,
                  hidden: hiddenCount,
                  // As the changes, only while the home can be asked.
                  trash:
                      listShown &&
                      home != null &&
                      home.files.changesFiles &&
                      home.files.hasTrash &&
                      notice == null,
                ),
                const SizedBox(width: Space.s100),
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
              child: this.selectable(
                CustomScrollView(
                  slivers: [
                    SliverPadding(
                      padding: const EdgeInsets.fromLTRB(
                        Space.s400,
                        Space.s100,
                        Space.s400,
                        Space.s600,
                      ),
                      sliver: SliverMainAxisGroup(
                        slivers: home == null
                            ? [SliverList.list(children: this.noHome(context))]
                            : this.sections(
                                context,
                                home: home,
                                notice: notice,
                                copy: copy,
                                listing: listing,
                                callable: callable,
                                changeable: changeable,
                              ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
    // A dialog's bars show in it, not also on the window beneath it.
    if (!this.widget.inDialog) return page;
    return ScaffoldMessenger(key: this.messenger, child: page);
  }

  /// The header's controls after the changes: Refresh, with `refresh`;
  /// what shows or hides the folder's `hidden` entries, if any; and the
  /// Trash, with `trash`. A phone's header keeps its width for the title, so
  /// there two or more share a menu, and one alone is a button.
  List<Widget> extras(
    BuildContext context, {
    required bool refresh,
    required int hidden,
    required bool trash,
  }) {
    final label = this.showHidden ? "Hide hidden" : "Show hidden ($hidden)";
    final icon = this.showHidden ? LxIcons.visibilityOff : LxIcons.visibility;
    void toggle() => this.setState(() => this.showHidden = !this.showHidden);

    if (MediaQuery.sizeOf(context).width < LxBreakpoints.wide) {
      final items = [
        if (refresh) _MenuItem(LxIcons.regenerate, "Refresh", this.refresh),
        if (hidden > 0) _MenuItem(icon, label, toggle),
        if (trash) _MenuItem(LxIcons.delete, "Trash", this.openTrash),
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
        _ => [_Menu(tooltip: "More", items: items)],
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
          label: Text(label),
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
          onPressed: () => this.pickHome(null),
          style: TextButton.styleFrom(padding: EdgeInsets.zero),
          child: Text("See ${newChats.name}'s files"),
        ),
      ),
    ];
  }

  /// An open file's text can be selected and copied, as a reply's can, in
  /// one selection across its pieces. A folder's listing is left as it is.
  Widget selectable(Widget child) => this.open == null
      ? child
      : MessageSelection(actions: const [], child: child);

  /// The folder's trail, the transfers, and the folder or file, as slivers.
  List<Widget> sections(
    BuildContext context, {
    required HomeView home,
    required FilesNotice? notice,
    required CopyView? copy,
    required ListedFolderState? listing,
    required bool callable,
    required bool changeable,
  }) {
    final p = LxPalette.of(context);
    final note = Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4);
    final folder = this.shownPath;
    final parts = crumbs(home.name, folder, home.files.folder?.share);
    final open = this.open;

    // Why the home can't be asked, or when a copy is from, and what mends it.
    Widget homeNote(FilesNotice notice) => _Notice(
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
        NoticeAction.pair => OutlinedButton(
          onPressed: () =>
              unawaited(showPairDialog(context, this.store, home.id)),
          style: smallOutlined(),
          child: const Text("Pair this device"),
        ),
        null => null,
      },
    );

    final List<Widget> shown;
    if (notice != null && copy == null) {
      shown = [SliverToBoxAdapter(child: homeNote(notice))];
    } else if (this.trash case final trash?) {
      shown = this.trashSections(context, home, trash);
    } else if (open != null) {
      shown = [
        SliverList.list(
          children: this.fileSections(
            context,
            home,
            open,
            back: parts.last.label,
          ),
        ),
      ];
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
            onOpen: (entry) {
              final path = childPath(folder, entry.name);
              if (entry.kind != FileKind.dir) return this.openFile(path, entry);
              this.leftAt[folder] = page;
              this.go(path);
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

    final trail = _Trail(crumbs: parts, file: open?.name, onGo: this.go);
    return [
      // Not part of an open file's selection: only its text is.
      SliverList.list(
        children: [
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
          if (this.problem case final problem?)
            SelectionContainer.disabled(
              child: Padding(
                padding: const EdgeInsets.only(top: Space.s300),
                child: Row(
                  children: [
                    Expanded(child: ErrorLine(problem)),
                    TextButton(
                      onPressed: () => this.setState(() => this.problem = null),
                      child: const Text("Dismiss"),
                    ),
                  ],
                ),
              ),
            ),
          const SizedBox(height: Space.s300),
          if (copy != null)
            SelectionContainer.disabled(
              child: Padding(
                padding: const EdgeInsets.only(bottom: Space.s300),
                child: homeNote(
                  copyNotice(home, this.store.readCredit, copy.matchedAt),
                ),
              ),
            ),
        ],
      ),
      ...shown,
    ];
  }

  /// The open file, in the list's place: its name and size, Download if
  /// it can, what it holds as the web shows it, and the way back to the
  /// folder labelled `back`. Its text comes in pieces, for the list to lay
  /// out only those in view.
  List<Widget> fileSections(
    BuildContext context,
    HomeView home,
    _OpenFile open, {
    required String back,
  }) {
    final p = LxPalette.of(context);
    final note = Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4);
    final read = this.read;
    final state = read?.state ?? const LoadingFileState();
    final name = open.name;
    final size = switch (state) {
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

    final bytes = read?.picture;
    final List<Widget> shown = switch (state) {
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
      TextFileState(:final markdown?) => _markdownPieces(markdown),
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

    return [
      if (home.files.file?.newer case final newer?)
        SelectionContainer.disabled(
          child: Padding(
            padding: const EdgeInsets.only(bottom: Space.s300),
            child: _NewerBar(newer: newer, onShow: this.readFile),
          ),
        ),
      SelectionContainer.disabled(
        child: _FileHead(
          name: name,
          size: size,
          onOpen: pdf == null
              ? null
              : () => unawaited(this.showPdf(name, pdf())),
          onDownload: download,
        ),
      ),
      const SizedBox(height: Space.s300),
      ...shown,
      const SizedBox(height: Space.s300),
      SelectionContainer.disabled(
        child: Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(
            onPressed: this.up,
            style: TextButton.styleFrom(padding: EdgeInsets.zero),
            icon: const Icon(LxIcons.chevronLeft, size: 18),
            label: Text("Back to $back"),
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
List<Widget> _markdownPieces(List<MdBlock> blocks) {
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
          horizontal: Space.s200,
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
            Icon(LxIcons.chevronDown, size: 20, color: p.fgSecondary),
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
/// menu downloads a file, and with `changeable`, renames or deletes it.
class _Entries extends StatelessWidget {
  const _Entries({
    required this.label,
    required this.entries,
    required this.wake,
    required this.callable,
    required this.changeable,
    required this.onOpen,
    required this.onDownload,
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
  final ValueChanged<FileEntryView> onRename;
  final ValueChanged<FileEntryView> onDelete;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final detail = _detail(context);
    return SliverSemantics(
      label: this.label,
      container: true,
      sliver: SliverList.builder(
        itemCount: this.entries.length,
        itemBuilder: (context, i) {
          final entry = this.entries[i];
          final unkept =
              this.wake != null && !entry.kept && entry.kind != FileKind.other;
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
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: switch (entry.kind) {
                    _ when unkept => p.fgTertiary,
                    FileKind.other => p.fgSecondary,
                    _ => p.foreground,
                  },
                ),
              ),
              subtitle: entry.kind == FileKind.other
                  ? Text("Can't be opened here", style: detail)
                  : null,
              trailing: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (entry.size case final size?)
                    Text(
                      formatBytes(size),
                      style: unkept
                          ? detail.copyWith(color: p.fgTertiary)
                          : detail,
                    ),
                  if (this.callable &&
                      (this.changeable || entry.kind == FileKind.file))
                    _Menu(
                      tooltip: "More for ${entry.name}",
                      color: p.fgSecondary,
                      items: [
                        if (entry.kind == FileKind.file)
                          _MenuItem(
                            LxIcons.download,
                            "Download",
                            () => this.onDownload(entry),
                          ),
                        if (this.changeable) ...[
                          _MenuItem(
                            LxIcons.edit,
                            "Rename",
                            () => this.onRename(entry),
                          ),
                          _MenuItem(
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
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: p.foreground),
              ),
              subtitle: _FromWhen(
                from: "From ${trailText(this.home, entry.from)}",
                when: "Deleted ${formatWhenAgo(entry.deletedAt)}",
                style: detail,
              ),
              trailing: _Menu(
                tooltip: "More for ${entry.name}",
                color: p.fgSecondary,
                items: [
                  _MenuItem(
                    LxIcons.putBack,
                    "Put back",
                    () => this.onPutBack(entry),
                  ),
                  _MenuItem(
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

/// A list's row's padding, its menu's button at its end.
const _rowPadding = EdgeInsets.only(left: Space.s400, right: Space.s100);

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

/// What a menu does: `label`, by `icon`, in the error color if it's
/// `destructive`.
class _MenuItem {
  const _MenuItem(
    this.icon,
    this.label,
    this.onSelected, {
    this.destructive = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback onSelected;
  final bool destructive;
}

/// A menu of `items`, behind a button of the `color` given, else of the
/// icons' around it.
class _Menu extends StatelessWidget {
  const _Menu({required this.tooltip, required this.items, this.color});

  final String tooltip;
  final List<_MenuItem> items;
  final Color? color;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return PopupMenuButton<VoidCallback>(
      tooltip: this.tooltip,
      icon: Icon(LxIcons.more, color: this.color),
      position: PopupMenuPosition.under,
      onSelected: (selected) => selected(),
      itemBuilder: (context) => [
        for (final item in this.items)
          PopupMenuItem(
            value: item.onSelected,
            child: Row(
              children: [
                Icon(
                  item.icon,
                  size: 18,
                  color: item.destructive ? p.error : p.fgSecondary,
                ),
                const SizedBox(width: Space.s300),
                Text(
                  item.label,
                  style: TextStyle(color: item.destructive ? p.error : null),
                ),
              ],
            ),
          ),
      ],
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
  });

  final IconData icon;
  final String? title;
  final String text;
  final Widget? action;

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
                Text(this.text, style: style),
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
            "This file is no longer there.",
            style: Fonts.fontUI.copyWith(color: p.foreground, height: 1.4),
          ),
        ),
      },
    );
  }
}

/// An open file's name and size, with Open PDF and Download if given.
class _FileHead extends StatelessWidget {
  const _FileHead({
    required this.name,
    required this.size,
    required this.onOpen,
    required this.onDownload,
  });

  final String name;
  final int? size;

  /// Opens a PDF in the system's viewer.
  final VoidCallback? onOpen;
  final VoidCallback? onDownload;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final size = this.size;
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
        if (this.onOpen case final onOpen?)
          OutlinedButton(
            onPressed: onOpen,
            style: smallOutlined(),
            child: const Text("Open PDF"),
          ),
        if (this.onDownload case final onDownload?)
          OutlinedButton.icon(
            onPressed: onDownload,
            style: smallOutlined(),
            icon: const Icon(LxIcons.download, size: 16),
            label: const Text("Download"),
          ),
      ],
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
      child: Text(
        this.text,
        style: Fonts.fontMono.copyWith(
          color: p.foreground,
          fontSize: Fonts.size200,
          height: 1.55,
        ),
      ),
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
  Widget build(BuildContext context) => AlertDialog(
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
