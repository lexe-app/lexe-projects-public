// The tabs of the panel beside a chat: each chat's own, kept in memory until
// the app quits. A tab is the file browser at a place of its own.

import 'dart:async' show scheduleMicrotask;

import 'package:flutter/foundation.dart' show ChangeNotifier, VoidCallback;
import 'package:lexe_bot/files.dart' show FilesPlace, baseName;
import 'package:lexe_bot/store.dart' show ClientStore;

/// A file browser at `place`, which its moves change.
typedef FilesTab = ({int id, FilesPlace place});

/// Whether `a` and `b` show the same file, folder or Trash.
bool _same(FilesPlace a, FilesPlace b) {
  if (a.home != b.home || a.trash != b.trash) return false;
  if (a.trash) return true;
  return a.file == b.file && (a.file != null || a.folder == b.folder);
}

/// The words that the tab at `place` goes by: a folder's or a file's name, or
/// at the top folder the home's, `home`.
String tabName(FilesPlace place, String? home) {
  if (place.trash) return "Trash";
  final path = place.file ?? place.folder;
  if (path.isEmpty || path == "~") return home ?? "Files";
  return baseName(path);
}

/// One chat's tabs: their order, the one shown, and whether the panel is
/// hidden, its tabs kept.
class ChatTabs {
  ChatTabs._(this._changed);

  final VoidCallback _changed;

  static int _lastId = 0;

  List<FilesTab> _tabs = const [];
  int? _active;
  bool _hidden = false;

  List<FilesTab> get tabs => this._tabs;

  /// The tab shown; none while there are none.
  FilesTab? get current =>
      this._tabs.where((tab) => tab.id == this._active).firstOrNull;

  /// Whether there is a panel to show, and it isn't hidden.
  bool get shown => this._tabs.isNotEmpty && !this._hidden;

  /// The tab at `place` already, if one is.
  FilesTab? find(FilesPlace place) =>
      this._tabs.where((tab) => _same(tab.place, place)).firstOrNull;

  /// Shows `place`, and the panel: in the tab at it already, unless `fresh`,
  /// else in a new tab at the end.
  void open(FilesPlace place, {bool fresh = false}) {
    var tab = fresh ? null : this.find(place);
    if (tab == null) {
      tab = (id: ++ChatTabs._lastId, place: place);
      this._tabs = [...this._tabs, tab];
    }
    this._active = tab.id;
    this._hidden = false;
    this._changed();
  }

  /// Shows tab `id`, if there is one still.
  void choose(int id) {
    if (!this._tabs.any((tab) => tab.id == id)) return;
    this._active = id;
    this._changed();
  }

  /// Closes tab `id`: the one after it shows in its place, else the one
  /// before.
  void close(int id) {
    final at = this._tabs.indexWhere((tab) => tab.id == id);
    if (at < 0) return;
    this._tabs = [...this._tabs]..removeAt(at);
    if (id == this._active) {
      final next = this._tabs.elementAtOrNull(at) ?? this._tabs.lastOrNull;
      this._active = next?.id;
    }
    this._changed();
  }

  /// Says that the browser in tab `id` is at `place` now.
  void move(int id, FilesPlace place) {
    this._tabs = [
      for (final tab in this._tabs)
        if (tab.id == id) (id: id, place: place) else tab,
    ];
    this._changed();
  }

  void show() => this._setHidden(false);

  /// Hides the panel, and keeps its tabs.
  void hide() => this._setHidden(true);

  void _setHidden(bool hidden) {
    if (hidden == this._hidden) return;
    this._hidden = hidden;
    this._changed();
  }
}

/// Every chat's tabs in one store's app, and what else decides what a panel
/// may show. It tells of each change.
class TabPanels extends ChangeNotifier {
  TabPanels._(ClientStore store) {
    store.onForget((chats) {
      if (chats == null) {
        this._chats.clear();
      } else {
        chats.forEach(this._chats.remove);
      }
      this.notifyListeners();
    });
  }

  final Map<String, ChatTabs> _chats = {};

  double? _width;

  /// The panel's width beside a chat, as its edge was last moved: one for
  /// every chat, until the app quits. None until then, for its share of the
  /// room.
  double? get width => this._width;
  set width(double? width) {
    if (width == this._width) return;
    this._width = width;
    this.notifyListeners();
  }

  /// How many Files are open as a page or in a dialog.
  int _files = 0;

  /// How many panels are open as a page of their own.
  int _pages = 0;

  /// Chat `chat`'s tabs, none at first.
  ChatTabs of(String chat) =>
      this._chats[chat] ??= ChatTabs._(this.notifyListeners);

  /// Whether Files is open over the app. The core holds one folder and one
  /// file a home, which are then that Files', so no panel shows a browser.
  bool get underFiles => this._files > 0;

  /// Whether a panel is open as a page of its own.
  bool get paged => this._pages > 0;

  /// Says that Files opened over the app. Called as it is built, so it tells
  /// of that once the frame is.
  void filesOpened() {
    this._files++;
    scheduleMicrotask(this.notifyListeners);
  }

  /// Says that it closed.
  void filesClosed() {
    this._files--;
    scheduleMicrotask(this.notifyListeners);
  }

  void pageOpened() => this._pages++;

  void pageClosed() {
    this._pages--;
    scheduleMicrotask(this.notifyListeners);
  }
}

final Expando<TabPanels> _perStore = Expando();

/// The tabs of the chats in `store`'s app.
TabPanels tabPanelsOf(ClientStore store) =>
    _perStore[store] ??= TabPanels._(store);
