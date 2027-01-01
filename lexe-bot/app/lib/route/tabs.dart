// The panel that shows a chat's tabs: beside the chat in a window with the
// room, in the chat's place in a narrower one, and as a page over it on a
// phone. With it, the button that shows and hides it.

import 'dart:async' show scheduleMicrotask, unawaited;
import 'dart:math' show max;

import 'package:flutter/gestures.dart' show DragStartBehavior;
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/files.dart' show FilesPlace;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/tabs.dart'
    show ChatTabs, FilesTab, TabPanels, tabName, tabPanelsOf;
import 'package:lexe_bot/widget/components.dart'
    show FadedEdges, isDesktop, phoneIconTarget;

/// How a window shows a chat's tabs.
enum PanelForm {
  /// As a page over the chat: a phone.
  page,

  /// In the chat's place, beside the sidebar.
  cover,

  /// Beside the chat.
  beside,
}

/// How the window of `context` shows a chat's tabs. Large text needs more
/// room beside the chat.
PanelForm panelForm(BuildContext context) {
  final window = MediaQuery.sizeOf(context).width;
  if (window < LxBreakpoints.wide) return PanelForm.page;
  final room = MediaQuery.textScalerOf(context).scale(16) * 68;
  return window >= LxBreakpoints.beside && window >= room
      ? PanelForm.beside
      : PanelForm.cover;
}

/// The least width of the chat beside the panel.
const double _chatMin = 360;

/// The least width of the panel beside a chat.
const double _panelMin = 400;

/// The width under which a drag of the panel's edge, let go, hides the panel:
/// what the pointer would give it, as the panel itself stays at [_panelMin].
const double _panelHides = 240;

/// The top folder of `home`, where a first tab opens.
FilesPlace _top(String home) =>
    (home: home, folder: "", file: null, trash: false);

/// Whether a file is edited in a panel. An edit in Files over the app is not
/// one: no panel shows a browser under it.
bool editsInPanel(ClientStore store) =>
    editsOf(store).editing && !tabPanelsOf(store).underFiles;

/// Shows `place` in chat `chat`'s panel, from that chat: in the tab at it
/// already, else in a new tab, once an edit in the tab shown may go.
Future<void> openTab(
  BuildContext context,
  ClientStore store, {
  required String chat,
  required FilesPlace place,
}) async {
  final tabs = tabPanelsOf(store).of(chat);
  final found = tabs.find(place);
  final stays = found != null && found.id == tabs.current?.id;
  if (!stays && !await editsOf(store).mayLeave()) return;
  if (!context.mounted) return;
  tabs.open(place);
  if (panelForm(context) == PanelForm.page) pushTabsPage(context, store, chat);
}

/// Opens chat `chat`'s panel as a page, as a phone shows it.
void pushTabsPage(BuildContext context, ClientStore store, String chat) =>
    unawaited(
      Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => _TabsPage(store: store, chat: chat),
        ),
      ),
    );

/// Hides `tabs`' panel, once an edit in it may go.
Future<void> _hide(ClientStore store, ChatTabs tabs) async {
  if (await editsOf(store).mayLeave()) tabs.hide();
}

/// Shows chat `chat`'s tabs, or opens one on its home, `home`, if it has none.
void showTabs(
  BuildContext context,
  ClientStore store, {
  required String chat,
  required String home,
}) {
  final tabs = tabPanelsOf(store).of(chat);
  if (tabs.tabs.isEmpty) {
    unawaited(openTab(context, store, chat: chat, place: _top(home)));
    return;
  }
  tabs.show();
  if (panelForm(context) == PanelForm.page) pushTabsPage(context, store, chat);
}

/// Shows and hides the panel of chat `chat`, whose home is `home`, with how
/// many tabs it keeps; with none, it opens a file browser there. It is the
/// window's top right control: at the end of the chat's header while the
/// panel is hidden, and of the panel's strip, as `inPanel`, while it shows, so
/// that a second press in the same place undoes the first.
class TabsButton extends StatelessWidget {
  const TabsButton({
    super.key,
    required this.store,
    required this.chat,
    required this.home,
    this.inPanel = false,
  });

  final ClientStore store;
  final String chat;
  final String home;
  final bool inPanel;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: tabPanelsOf(this.store),
    builder: (context, _) {
      final p = LxPalette.of(context);
      final tabs = tabPanelsOf(this.store).of(this.chat);
      // The panel's strip has it while the panel shows. A phone's page covers
      // the header, whatever its tabs.
      if (!this.inPanel && tabs.shown && panelForm(context) != PanelForm.page) {
        return const SizedBox.shrink();
      }
      final count = tabs.tabs.length;
      final label = this.inPanel ? "Hide tabs" : "Show tabs";
      const icon = Icon(LxIcons.panel, size: 20);

      void onPressed() {
        if (this.inPanel) return unawaited(_hide(this.store, tabs));
        showTabs(context, this.store, chat: this.chat, home: this.home);
      }

      if (count == 0) {
        return IconButton(
          tooltip: label,
          style: isDesktop ? null : phoneIconTarget,
          onPressed: onPressed,
          icon: icon,
        );
      }
      final words = count == 1 ? "1 tab" : "$count tabs";
      final phone = panelForm(context) == PanelForm.page;
      return Semantics(
        container: true,
        button: true,
        label: "$label, $count open",
        onTap: onPressed,
        excludeSemantics: true,
        child: Tooltip(
          message: label,
          child: TextButton.icon(
            onPressed: onPressed,
            style: TextButton.styleFrom(
              backgroundColor: this.inPanel ? p.userBubble : null,
              padding: const EdgeInsets.symmetric(horizontal: Space.s200),
              minimumSize: const Size(40, 36),
              // A finger's target reaches past what is drawn.
              tapTargetSize: isDesktop
                  ? MaterialTapTargetSize.shrinkWrap
                  : MaterialTapTargetSize.padded,
            ),
            // Last, so that it stays put as the count comes and goes.
            iconAlignment: IconAlignment.end,
            icon: icon,
            label: Text(phone ? "$count" : words),
          ),
        ),
      );
    },
  );
}

/// The open chat, `child`, with its panel beside it or in its place, while
/// the panel shows. Each keeps its state as the window's width changes, an
/// edit of a file too.
class ChatWithTabs extends StatefulWidget {
  const ChatWithTabs({
    super.key,
    required this.store,
    required this.onComposer,
    required this.child,
  });

  final ClientStore store;

  /// Gives the message box the focus.
  final VoidCallback onComposer;
  final Widget child;

  @override
  State<ChatWithTabs> createState() => _ChatWithTabsState();
}

class _ChatWithTabsState extends State<ChatWithTabs> {
  /// The chat whose panel shows, its home, and its tabs.
  ({String id, String home, ChatTabs tabs})? chat;

  /// Whether that chat was open already when this was last built.
  bool stayed = false;

  /// The drag of the panel's edge under way: the panel's width as the pointer
  /// would have it, and the width set before.
  ({double to, double? before})? drag;

  /// Whether the drag, let go now, would hide the panel.
  bool get hides => (this.drag?.to ?? double.infinity) < _panelHides;

  void dragStart(double width) => this.setState(
    () => this.drag = (to: width, before: tabPanelsOf(this.widget.store).width),
  );

  /// Moves the edge `dx` to the right, for a panel of `most` at the widest.
  void dragBy(double dx, double most) {
    final drag = this.drag;
    if (drag == null) return;
    final to = drag.to - dx;
    this.setState(() => this.drag = (to: to, before: drag.before));
    tabPanelsOf(this.widget.store).width = to.clamp(_panelMin, most);
  }

  /// Ends the drag: under the limit, the panel hides, at its width before.
  void dragEnd(ChatTabs tabs) {
    final before = this.drag?.before;
    final hides = this.hides;
    this.setState(() => this.drag = null);
    if (!hides) return;
    tabPanelsOf(this.widget.store).width = before;
    unawaited(_hide(this.widget.store, tabs));
  }

  /// Undoes the drag, as the system took the pointer or the edge went.
  void dragCancel() {
    final drag = this.drag;
    if (drag == null) return;
    this.drag = null;
    if (this.mounted) this.setState(() {});
    tabPanelsOf(this.widget.store).width = drag.before;
  }

  /// Follows the open chat, but not away from a panel in which a file is
  /// edited: what goes to another chat asks about the edit first, but for a
  /// chat that goes by itself, as one deleted elsewhere.
  void follow() {
    final store = this.widget.store;
    if (this.chat != null && editsInPanel(store)) return;
    final open = store.chat.value;
    this.stayed = this.chat?.id == open?.id;
    this.chat = open == null
        ? null
        : (id: open.id, home: open.home, tabs: tabPanelsOf(store).of(open.id));
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final panels = tabPanelsOf(store);
    return ListenableBuilder(
      listenable: Listenable.merge([store.chat, panels, editsOf(store)]),
      builder: (context, _) {
        this.follow();
        final chat = this.chat;
        final shown = chat != null && chat.tabs.shown;
        final beside = panelForm(context) == PanelForm.beside;
        final covers = shown && !beside;
        return PopScope(
          canPop: !covers && !(shown && editsOf(store).editing),
          onPopInvokedWithResult: (didPop, _) {
            if (didPop) return;
            unawaited(
              covers ? _hide(store, chat.tabs) : editsOf(store).mayLeave(),
            );
          },
          child: LayoutBuilder(
            builder: (context, constraints) {
              final room = constraints.maxWidth;
              final width = beside
                  ? this._panelWidth(room, set: panels.width)
                  : room;
              return Stack(
                children: [
                  Positioned.fill(
                    key: const ValueKey("chat"),
                    right: shown && beside ? width : 0,
                    child: Visibility(
                      visible: !covers,
                      maintainState: true,
                      child: SafeArea(
                        left: false,
                        right: !shown || !beside,
                        bottom: false,
                        child: this.widget.child,
                      ),
                    ),
                  ),
                  if (shown)
                    Positioned(
                      key: const ValueKey("panel"),
                      top: 0,
                      right: 0,
                      bottom: 0,
                      width: width,
                      child: DecoratedBox(
                        position: DecorationPosition.foreground,
                        decoration: BoxDecoration(
                          border: beside
                              ? Border(
                                  left: BorderSide(
                                    color: LxPalette.of(context).border,
                                  ),
                                )
                              : null,
                        ),
                        // Faded while a drag let go there would hide it.
                        child: Opacity(
                          opacity: beside && this.hides ? 0.35 : 1,
                          child: _TabsPanel(
                            store: store,
                            chat: chat.id,
                            home: chat.home,
                            tabs: chat.tabs,
                            browses: !panels.underFiles && !panels.paged,
                            back: !beside,
                            // Another chat's, beside it, is no tab chosen.
                            takesFocus: !beside || this.stayed,
                            onComposer: this.widget.onComposer,
                          ),
                        ),
                      ),
                    ),
                  if (shown && beside)
                    Positioned(
                      top: 0,
                      right: width - _PanelEdge.reach / 2,
                      bottom: 0,
                      width: _PanelEdge.reach,
                      child: _PanelEdge(
                        width: width,
                        onDragStart: () => this.dragStart(width),
                        onDragBy: (dx) => this.dragBy(dx, room - _chatMin),
                        onDragEnd: () => this.dragEnd(chat.tabs),
                        onDragCancel: this.dragCancel,
                        onWiden: (by) => panels.width = this._panelWidth(
                          room,
                          set: this._panelWidth(room, set: panels.width) + by,
                        ),
                      ),
                    ),
                ],
              );
            },
          ),
        );
      },
    );
  }

  /// The panel's width beside the chat, of the `room` that the two share: as
  /// `set`, else three fifths of it, as far as the chat and the panel keep
  /// their least.
  double _panelWidth(double room, {double? set}) =>
      (set ?? room * 3 / 5).clamp(_panelMin, room - _chatMin);
}

/// The edge between a chat and the panel beside it, which sets the panel's
/// width as it moves: by a drag, or by the arrow keys while it has the focus.
/// Flutter has no control of its own for this.
class _PanelEdge extends StatefulWidget {
  const _PanelEdge({
    required this.width,
    required this.onDragStart,
    required this.onDragBy,
    required this.onDragEnd,
    required this.onDragCancel,
    required this.onWiden,
  });

  /// The panel's width.
  final double width;

  final VoidCallback onDragStart;

  /// Told how far to the right each move of a drag went.
  final ValueChanged<double> onDragBy;
  final VoidCallback onDragEnd;
  final VoidCallback onDragCancel;

  /// Told how much wider a key has the panel.
  final ValueChanged<double> onWiden;

  /// How wide it takes a press: a finger needs more than a pointer.
  static double get reach => isDesktop ? 9 : 24;

  /// How far a press of an arrow key moves it.
  static const double step = 16;

  @override
  State<_PanelEdge> createState() => _PanelEdgeState();
}

class _PanelEdgeState extends State<_PanelEdge> {
  /// Whether it is pointed at, dragged or has the focus, and shows so.
  bool hovered = false;
  bool dragged = false;
  bool focused = false;

  /// An edge that goes as it is dragged hears no more of the drag.
  @override
  void dispose() {
    if (this.dragged) scheduleMicrotask(this.widget.onDragCancel);
    super.dispose();
  }

  /// Ends the look of a drag, then does `job`.
  void end(VoidCallback job) {
    this.setState(() => this.dragged = false);
    job();
  }

  @override
  Widget build(BuildContext context) {
    final lit = this.hovered || this.dragged || this.focused;
    final pixels = this.widget.width.round();
    return Semantics(
      container: true,
      slider: true,
      label: "Panel width",
      value: "$pixels points",
      increasedValue: "${pixels + _PanelEdge.step.round()} points",
      decreasedValue: "${pixels - _PanelEdge.step.round()} points",
      onIncrease: () => this.widget.onWiden(_PanelEdge.step),
      onDecrease: () => this.widget.onWiden(-_PanelEdge.step),
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowLeft): () =>
              this.widget.onWiden(_PanelEdge.step),
          const SingleActivator(LogicalKeyboardKey.arrowRight): () =>
              this.widget.onWiden(-_PanelEdge.step),
        },
        child: Focus(
          debugLabel: "The panel's edge",
          onFocusChange: (focused) =>
              this.setState(() => this.focused = focused),
          child: MouseRegion(
            cursor: SystemMouseCursors.resizeColumn,
            onEnter: (_) => this.setState(() => this.hovered = true),
            onExit: (_) => this.setState(() => this.hovered = false),
            // A detector tells of a drag that the system took as of one let
            // go, but only after this has undone it.
            child: Listener(
              onPointerCancel: (_) => this.widget.onDragCancel(),
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                excludeFromSemantics: true,
                dragStartBehavior: DragStartBehavior.down,
                onHorizontalDragStart: (_) {
                  this.setState(() => this.dragged = true);
                  this.widget.onDragStart();
                },
                onHorizontalDragUpdate: (move) =>
                    this.widget.onDragBy(move.delta.dx),
                onHorizontalDragEnd: (_) => this.end(this.widget.onDragEnd),
                onHorizontalDragCancel: () =>
                    this.end(this.widget.onDragCancel),
                child: Center(
                  child: SizedBox(
                    width: 3,
                    height: double.infinity,
                    child: ColoredBox(
                      color: lit
                          ? LxPalette.of(context).fgTertiary
                          : Colors.transparent,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A chat's panel as a phone's page. It leaves by itself once the panel is
/// hidden, its last tab closes, the app shows another chat, or the window has
/// room for the panel without it; but never with a file edited in it.
class _TabsPage extends StatefulWidget {
  const _TabsPage({required this.store, required this.chat});

  final ClientStore store;
  final String chat;

  @override
  State<_TabsPage> createState() => _TabsPageState();
}

class _TabsPageState extends State<_TabsPage> {
  late final TabPanels panels = tabPanelsOf(this.widget.store);

  /// Kept through the chat's deletion, for an edit that outlives it.
  late final ChatTabs tabs = this.panels.of(this.widget.chat);
  late final String home = this.widget.store.chat.value?.home ?? "";

  @override
  void initState() {
    super.initState();
    this.panels.pageOpened();
  }

  @override
  void dispose() {
    this.panels.pageClosed();
    super.dispose();
  }

  /// Leaves, once nothing is over the page.
  void leave() {
    if (!(ModalRoute.isCurrentOf(this.context) ?? false)) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted && ModalRoute.of(this.context)!.isCurrent) {
        Navigator.of(this.context).pop();
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final edits = editsOf(store);
    final phone = panelForm(context) == PanelForm.page;
    return ListenableBuilder(
      listenable: Listenable.merge([store.chat, this.panels, edits]),
      builder: (context, _) {
        // Another chat may be open over this page's.
        final open = store.chat.value?.id == this.widget.chat;
        final stays = edits.editing || (phone && this.tabs.shown && open);
        if (!stays) this.leave();
        return PopScope(
          canPop: !edits.editing,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) return unawaited(_hide(store, this.tabs));
            // A window made wide shows the panel without the page.
            if (phone) this.tabs.hide();
          },
          child: Scaffold(
            body: _TabsPanel(
              store: store,
              chat: this.widget.chat,
              home: this.home,
              tabs: this.tabs,
              browses: !this.panels.underFiles && (edits.editing || open),
              back: true,
            ),
          ),
        );
      },
    );
  }
}

/// A chat's tabs in a strip, over the file browser of the one shown. The
/// strip's colour runs up under the system's bar, as the chats' does.
class _TabsPanel extends StatelessWidget {
  const _TabsPanel({
    required this.store,
    required this.chat,
    required this.home,
    required this.tabs,
    required this.browses,
    required this.back,
    this.takesFocus = true,
    this.onComposer,
  });

  final ClientStore store;
  final String chat;

  /// The chat's home, where a new tab opens.
  final String home;
  final ChatTabs tabs;

  /// Whether the browser may show: the core holds one place a home, so only
  /// one Files may have it.
  final bool browses;

  /// Whether the chat is out of sight, and the strip has the way back to it.
  final bool back;

  /// Whether it takes the focus, on a computer, as it or another tab shows.
  final bool takesFocus;

  /// Gives the chat's message box the focus.
  final VoidCallback? onComposer;

  /// Shows the chat again, if it's out of sight, and on a computer gives its
  /// message box the focus.
  Future<void> toChat() async {
    if (!await editsOf(this.store).mayLeave()) return;
    if (this.back) this.tabs.hide();
    final onComposer = this.onComposer;
    if (!isDesktop || onComposer == null) return;
    // The box takes no focus until the frame that shows it.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => onComposer())
      ..ensureVisualUpdate();
  }

  Future<void> choose(FilesTab tab) async {
    if (tab.id == this.tabs.current?.id) return;
    if (await editsOf(this.store).mayLeave()) this.tabs.choose(tab.id);
  }

  /// Closes `tab`, once an edit in it may go.
  Future<void> close(FilesTab tab) async {
    final shown = tab.id == this.tabs.current?.id;
    if (shown && !await editsOf(this.store).mayLeave()) return;
    this.tabs.close(tab.id);
    if (this.tabs.tabs.isEmpty) await this.toChat();
  }

  Future<void> add() async {
    if (!await editsOf(this.store).mayLeave()) return;
    this.tabs.open(_top(this.home), fresh: true);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final current = this.tabs.current;
    final top = MediaQuery.paddingOf(context).top;
    return CallbackShortcuts(
      // An edit takes its own Escape first.
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            unawaited(this.toChat()),
      },
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        label: "Tabs",
        child: SafeArea(
          top: false,
          bottom: false,
          left: panelForm(context) == PanelForm.page,
          child: Column(
            children: [
              // Made anew, to take the focus, as another tab shows and as the
              // panel comes to cover the chat; but a file's edit keeps it.
              if (current != null)
                _PanelFocus(
                  key: ValueKey((current.id, this.back)),
                  takes:
                      isDesktop &&
                      this.takesFocus &&
                      !editsOf(this.store).editing,
                ),
              Container(
                height: 56 + top,
                decoration: BoxDecoration(
                  color: p.sidebar,
                  border: Border(bottom: BorderSide(color: p.border)),
                ),
                padding: EdgeInsets.only(
                  top: top,
                  left: this.back ? Space.s100 : Space.s200,
                  right: isDesktop ? Space.s200 : Space.s100,
                ),
                // The bar's colour hides the page's ink, so it has its own.
                child: Material(
                  type: MaterialType.transparency,
                  child: Row(
                    children: [
                      if (this.back) ...[
                        _BackToChat(onPressed: () => unawaited(this.toChat())),
                        SizedBox(
                          height: 20,
                          child: VerticalDivider(
                            width: Space.s200,
                            color: p.border,
                          ),
                        ),
                      ],
                      Expanded(
                        child: ValueListenableBuilder(
                          valueListenable: this.store.homes,
                          builder: (context, _, _) => _TabStrip(
                            tabs: [
                              for (final tab in this.tabs.tabs)
                                (
                                  tab: tab,
                                  name: tabName(
                                    tab.place,
                                    this.store.home(tab.place.home)?.name,
                                  ),
                                ),
                            ],
                            current: current?.id,
                            onChoose: (tab) => unawaited(this.choose(tab)),
                            onClose: (tab) => unawaited(this.close(tab)),
                            onAdd: () => unawaited(this.add()),
                          ),
                        ),
                      ),
                      TabsButton(
                        store: this.store,
                        chat: this.chat,
                        home: this.home,
                        inPanel: true,
                      ),
                    ],
                  ),
                ),
              ),
              Expanded(
                child: current == null || !this.browses
                    ? const SizedBox.expand()
                    : FilesPage.inside(
                        key: ValueKey(current.id),
                        store: this.store,
                        place: current.place,
                        onPlace: (place) => this.tabs.move(current.id, place),
                        changes: this.store.blocks.filesChanged,
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Takes the focus as it is first built, if it `takes` it, so that the panel's
/// keys work before anything in the panel is pressed.
class _PanelFocus extends StatefulWidget {
  const _PanelFocus({super.key, required this.takes});

  final bool takes;

  @override
  State<_PanelFocus> createState() => _PanelFocusState();
}

class _PanelFocusState extends State<_PanelFocus> {
  final FocusNode node = FocusNode(skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (!this.widget.takes) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) this.node.requestFocus();
    });
  }

  @override
  void dispose() {
    this.node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: this.node,
    includeSemantics: false,
    child: const SizedBox.shrink(),
  );
}

/// "Chat", the way back to it: on a phone the arrow alone, to leave the tabs
/// room.
class _BackToChat extends StatelessWidget {
  const _BackToChat({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => panelForm(context) == PanelForm.page
      ? IconButton(
          tooltip: "Chat",
          style: isDesktop ? null : phoneIconTarget,
          onPressed: this.onPressed,
          icon: Icon(LxIcons.back),
        )
      : TextButton.icon(
          onPressed: this.onPressed,
          icon: Icon(LxIcons.back, size: 18),
          label: const Text("Chat"),
        );
}

typedef _NamedTab = ({FilesTab tab, String name});

/// The tabs, as many as fit, the rest a scroll away, then the button for
/// another. Tabs get narrower before they scroll.
class _TabStrip extends StatefulWidget {
  const _TabStrip({
    required this.tabs,
    required this.current,
    required this.onChoose,
    required this.onClose,
    required this.onAdd,
  });

  final List<_NamedTab> tabs;
  final int? current;
  final ValueChanged<FilesTab> onChoose;
  final ValueChanged<FilesTab> onClose;
  final VoidCallback onAdd;

  @override
  State<_TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<_TabStrip> with TickerProviderStateMixin {
  _StripController? controller;

  int get index {
    final tabs = this.widget.tabs;
    final at = tabs.indexWhere((each) => each.tab.id == this.widget.current);
    return at < 0 ? 0 : at;
  }

  @override
  void initState() {
    super.initState();
    this.follow();
  }

  @override
  void didUpdateWidget(_TabStrip old) {
    super.didUpdateWidget(old);
    this.follow();
  }

  @override
  void dispose() {
    this.controller?.dispose();
    super.dispose();
  }

  /// Has the tab bar show the tabs as they are. A bar's count of tabs is its
  /// controller's for good.
  void follow() {
    final count = this.widget.tabs.length;
    if (this.controller?.length == count) {
      return this.controller!.follow(this.index);
    }
    this.controller?.dispose();
    this.controller = _StripController(
      length: count,
      initialIndex: this.index,
      vsync: this,
      onChoose: (index) => this.widget.onChoose(this.widget.tabs[index].tab),
    );
  }

  /// The widths a tab may have. The one shown keeps [closes], room for its
  /// name and its button; another under that drops its button for its name.
  static const double most = 192;
  static const double least = 96;
  static double get closes => isDesktop ? 128 : 144;

  /// The room that the button for another tab takes.
  static const double add = 44;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tabs = this.widget.tabs;
    // As tall as a finger needs on a phone, though drawn as on a computer.
    const drawn = 36.0;
    final height = isDesktop ? drawn : 44.0;
    final name = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      fontVariations: [context.fonts.weightMedium],
    );
    return LayoutBuilder(
      builder: (context, room) {
        // An even share each, or once that is too little for the one shown,
        // an even share of what it leaves.
        final shared = room.maxWidth - add;
        final even = shared / max(tabs.length, 1);
        final shown = even.clamp(closes, most);
        final width = even >= closes
            ? shown
            : max((shared - closes) / max(tabs.length - 1, 1), least);
        bool shows(FilesTab tab) => tab.id == this.widget.current;
        return Row(
          children: [
            Flexible(
              child: FadedEdges(
                axis: Axis.horizontal,
                shaded: false,
                child: TabBar(
                  controller: this.controller,
                  isScrollable: true,
                  tabAlignment: TabAlignment.start,
                  labelPadding: EdgeInsets.zero,
                  labelColor: p.foreground,
                  unselectedLabelColor: p.fgSecondary,
                  labelStyle: name,
                  unselectedLabelStyle: name,
                  dividerHeight: 0,
                  indicatorWeight: 0,
                  indicatorSize: TabBarIndicatorSize.tab,
                  indicatorAnimation: TabIndicatorAnimation.linear,
                  indicatorPadding: EdgeInsets.symmetric(
                    horizontal: 1,
                    vertical: (height - drawn) / 2,
                  ),
                  indicator: BoxDecoration(
                    color: p.background,
                    border: Border.all(color: p.border),
                    borderRadius: BorderRadius.circular(LxRadius.r200),
                  ),
                  splashBorderRadius: BorderRadius.circular(LxRadius.r200),
                  tabs: [
                    for (final (:tab, :name) in tabs)
                      SizedBox(
                        width: shows(tab) ? shown : width,
                        height: height,
                        child: _TabLabel(
                          icon: tab.place.trash
                              ? LxIcons.delete
                              : tab.place.file == null
                              ? LxIcons.folder
                              : LxIcons.file,
                          name: name,
                          closes: width >= closes || shows(tab),
                          onClose: () => this.widget.onClose(tab),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            IconButton(
              tooltip: "New tab",
              style: isDesktop ? null : phoneIconTarget,
              onPressed: this.widget.onAdd,
              icon: const Icon(LxIcons.add, size: 20),
            ),
          ],
        );
      },
    );
  }
}

/// A tab bar's controller that asks for a tab that is pressed, by `onChoose`,
/// as an edit in the tab shown may keep it there, and shows one as told.
class _StripController extends TabController {
  _StripController({
    required super.length,
    required super.initialIndex,
    required super.vsync,
    required this.onChoose,
  });

  final ValueChanged<int> onChoose;

  @override
  void animateTo(int value, {Duration? duration, Curve curve = Curves.ease}) =>
      this.onChoose(value);

  void follow(int value) => super.animateTo(value);
}

/// What a tab holds: its icon, its name, and if `closes` its close button. A
/// middle click closes it too, as in a web browser.
class _TabLabel extends StatelessWidget {
  const _TabLabel({
    required this.icon,
    required this.name,
    required this.closes,
    required this.onClose,
  });

  final IconData icon;
  final String name;
  final bool closes;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) => Semantics(
    // A tab bar makes each tab one thing to a screen reader, its button too.
    customSemanticsActions: {
      const CustomSemanticsAction(label: "Close tab"): this.onClose,
    },
    child: GestureDetector(
      onTertiaryTapUp: (_) => this.onClose(),
      child: Row(
        children: [
          const SizedBox(width: Space.s300),
          Icon(this.icon, size: 16),
          const SizedBox(width: Space.s200),
          Expanded(
            child: Tooltip(
              message: this.name,
              excludeFromSemantics: true,
              child: Text(
                this.name,
                maxLines: 1,
                softWrap: false,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
          if (this.closes)
            ExcludeSemantics(
              child: IconButton(
                tooltip: "Close tab",
                onPressed: this.onClose,
                padding: EdgeInsets.zero,
                visualDensity: VisualDensity.standard,
                constraints: BoxConstraints.tightFor(
                  width: isDesktop ? 28 : 36,
                  height: isDesktop ? 28 : 44,
                ),
                style: IconButton.styleFrom(
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                ),
                icon: const Icon(LxIcons.close, size: 16),
              ),
            )
          else
            const SizedBox(width: Space.s200),
          const SizedBox(width: Space.s100),
        ],
      ),
    ),
  );
}
