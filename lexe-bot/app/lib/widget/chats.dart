// The list of chats, with the homes and the credit: the sidebar on a wide
// screen, and the first page on a phone.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatSummary,
        ExportParts,
        HaltView,
        HitsSearchView,
        OffSearchView,
        SearchHit,
        SearchingSearchView;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lexe_bot/credits.dart' show needsPlan, standing;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore, SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        FieldDialog,
        SectionLabel,
        Spinner,
        WholeWords,
        confirmForGood,
        isApple,
        isDesktop,
        phoneIconTarget;
import 'package:lexe_bot/widget/feedback.dart' show feedback, shareFeedback;
import 'package:lexe_bot/widget/homes.dart' show HomeLine, haltOf;
import 'package:lexe_bot/widget/incognito.dart'
    show
        IncognitoMask,
        MoreNewChats,
        endIncognito,
        endIncognitoChat,
        incognitoChat;
import 'package:lexe_bot/widget/sync.dart' show erasesDeleted, inFirstSync;

/// Opens chat `chat`, at block `at` if given, as a search hit opens its
/// message.
typedef OpenChat = void Function(String chat, {String? at});

/// The chats, newest first, then a line per home; or while the search has
/// words, the chats it found.
class ChatsList extends StatelessWidget {
  const ChatsList({
    super.key,
    required this.store,
    required this.onOpen,
    required this.onHome,
    this.onNewChat,
    this.onNewIncognito,
    this.selected,
    this.plan,
    this.padding = EdgeInsets.zero,
  });

  final ClientStore store;

  /// Opens a chat.
  final OpenChat onOpen;

  /// Opens Settings at the home given.
  final ValueChanged<String> onHome;

  /// Starts a new chat, from a row above the chats. None on a phone, whose
  /// button for it is at the bottom of the page.
  final VoidCallback? onNewChat;

  /// Starts an incognito chat, from that row's menu, where the home that new
  /// chats go to offers them.
  final VoidCallback? onNewIncognito;

  /// The open chat, highlighted on a wide screen; none for a new chat.
  final String? selected;

  /// On a phone, the plan, shown above the chats while the account can't
  /// run for want of one.
  final Widget? plan;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.chats,
        store.homes,
        store.credits,
        store.search,
        store.session,
        store.settings,
      ]),
      builder: (context, _) {
        final chats = store.chats.value;
        final firstSync = inFirstSync(store.session.value);
        final erases = erasesDeleted(store.session.value);
        final homes = store.homes.value;
        final credits = store.readCredit;
        final plan = needsPlan(standing(credits)) ? this.plan : null;
        // Each chat names its home only when there is more than one.
        final homeNames = homes.length > 1
            ? {for (final home in homes) home.id: home.name}
            : const <String, String>{};
        final halts = {for (final home in homes) home.id: ?haltOf(home)};
        return CustomScrollView(
          slivers: [
            SliverPadding(
              padding: this.padding.copyWith(bottom: 0),
              sliver: SliverList.list(
                children: [
                  const SectionLabel("CHATS"),
                  ChatSearchField(
                    key: const ValueKey("search"),
                    store: store,
                    onOpen: this.onOpen,
                  ),
                  if (plan != null)
                    Padding(
                      padding: const EdgeInsets.all(Space.s400),
                      child: plan,
                    ),
                ],
              ),
            ),
            if (store.search.value
                case SearchingSearchView(:final hits) ||
                    HitsSearchView(:final hits))
              SliverPadding(
                padding: this.padding.copyWith(top: 0),
                sliver: SliverList.list(
                  children: [
                    for (final hit in hits)
                      SearchHitTile(
                        key: ValueKey(hit.chat),
                        hit: hit,
                        selected: hit.chat == this.selected,
                        onOpen: () => this.onOpen(hit.chat, at: hit.message),
                      ),
                    if (store.search.value case HitsSearchView(:final more))
                      if (hits.isEmpty)
                        const _Note("No chats match.")
                      else if (more)
                        const _Note(
                          "More chats match than are shown, so add a word to "
                          "narrow the search.",
                        ),
                  ],
                ),
              )
            else ...[
              if (this.onNewChat case final onNewChat?)
                SliverToBoxAdapter(
                  child: NewChatTile(
                    selected: this.selected == null,
                    onTap: onNewChat,
                    onIncognito: store.offersIncognito
                        ? this.onNewIncognito
                        : null,
                  ),
                ),
              if (chats.isNotEmpty)
                SliverList.builder(
                  itemCount: chats.length,
                  itemBuilder: (context, i) => ChatTile(
                    key: ValueKey(chats[i].id),
                    chat: chats[i],
                    home: homeNames[chats[i].home],
                    halt: halts[chats[i].home],
                    selected: chats[i].id == this.selected,
                    onOpen: () => this.onOpen(chats[i].id),
                    dispatch: store.dispatch,
                    exportChat: store.exportChat,
                    sendFeedback: store.sendFeedback,
                    erases: erases,
                    onEnd: () =>
                        unawaited(endIncognito(context, store, chats[i].id)),
                  ),
                ),
              // A first sync lists only the chats made here until it ends.
              if (firstSync)
                const SliverToBoxAdapter(child: _Note("Loading chats…"))
              // While the plan shows, it stands in the empty list's place.
              else if (chats.isEmpty && plan == null)
                const SliverToBoxAdapter(
                  child: _Note("Your chats will show here."),
                ),
              SliverPadding(
                padding: this.padding.copyWith(top: 0),
                sliver: SliverList.list(
                  children: [
                    const SectionLabel("HOMES"),
                    for (final home in homes)
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: Space.s200,
                        ),
                        child: HomeLine(
                          home: home,
                          credits: credits,
                          onTap: () => this.onHome(home.id),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ],
        );
      },
    );
  }
}

/// A line in the list's place: that it is empty, or of the search.
class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.s400),
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size200,
        height: 1.4,
      ),
    ),
  );
}

/// The search of the chats, which the core runs on this device: a field
/// whose words narrow the list to the chats found. Escape clears it, the
/// down arrow moves on to the chats found, and Enter opens the first.
class ChatSearchField extends StatefulWidget {
  const ChatSearchField({super.key, required this.store, required this.onOpen});

  final ClientStore store;

  /// Opens a chat found.
  final OpenChat onOpen;

  @override
  State<ChatSearchField> createState() => _ChatSearchFieldState();
}

class _ChatSearchFieldState extends State<ChatSearchField> {
  // As the core has it, so that the list, built again, shows the search.
  late final TextEditingController controller = TextEditingController(
    text: switch (this.widget.store.search.value) {
      OffSearchView() => "",
      SearchingSearchView(:final query) ||
      HitsSearchView(:final query) => query,
    },
  );

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  void search(String query) =>
      this.widget.store.dispatch(rs.SearchIntent(query: query));

  void clear() {
    this.controller.clear();
    this.search("");
  }

  static const escape = SingleActivator(LogicalKeyboardKey.escape);
  static const down = SingleActivator(LogicalKeyboardKey.arrowDown);

  /// Escape clears the field, unless an input method is composing, as the
  /// Escape is then the input method's; the down arrow moves on to the
  /// chats found.
  KeyEventResult onKey(FocusNode node, KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    final composing = this.controller.value.composing.isValid;
    if (escape.accepts(event, keyboard) && !composing) {
      this.clear();
    } else if (down.accepts(event, keyboard)) {
      FocusScope.of(this.context).nextFocus();
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  /// Opens the first chat found, if any.
  void openFirst() {
    if (this.widget.store.search.value
        case SearchingSearchView(:final hits) || HitsSearchView(:final hits)
        when hits.isNotEmpty) {
      this.widget.onOpen(hits.first.chat, at: hits.first.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.s200, 0, Space.s200, Space.s200),
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onKeyEvent: this.onKey,
        child: TextField(
          controller: this.controller,
          inputFormatters: const [_QueryBound()],
          onChanged: this.search,
          onSubmitted: (_) => this.openFirst(),
          textInputAction: TextInputAction.search,
          autocorrect: false,
          style: context.fonts.fontUI.copyWith(fontSize: Fonts.size200),
          decoration: InputDecoration(
            hintText: "Search chats",
            isDense: true,
            contentPadding: const EdgeInsets.symmetric(vertical: Space.s300),
            prefixIcon: Icon(LxIcons.search, size: 18, color: p.fgTertiary),
            suffixIcon: ListenableBuilder(
              listenable: this.controller,
              builder: (context, _) => this.controller.text.isEmpty
                  ? const SizedBox.shrink()
                  // Out of the focus order, so the down arrow skips it.
                  : ExcludeFocus(
                      child: IconButton(
                        tooltip: "Clear",
                        icon: const Icon(LxIcons.close, size: 18),
                        onPressed: this.clear,
                      ),
                    ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Keeps the field to the 256 characters of a query that the core searches
/// (`SearchView::MAX_QUERY_CHARS`), counting as it does, by Unicode scalar
/// value (Flutter's own limit counts graphemes), so all it shows is searched.
class _QueryBound extends TextInputFormatter {
  const _QueryBound();

  static const max = 256;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final runes = newValue.text.runes;
    if (runes.length <= max) return newValue;
    final text = String.fromCharCodes(runes.take(max));
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }
}

/// A chat the search found: its title and, unless its title matched, where
/// its text did, the matches marked, which it opens the chat at. The excerpt
/// is plain text, as the core cut it, never markdown.
class SearchHitTile extends StatelessWidget {
  const SearchHitTile({
    super.key,
    required this.hit,
    required this.selected,
    required this.onOpen,
  });

  final SearchHit hit;
  final bool selected;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final excerpt = this.hit.excerpt;
    final mark = TextStyle(
      color: p.foreground,
      backgroundColor: p.link.withValues(alpha: 0.18),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s200),
      child: Material(
        type: MaterialType.transparency,
        child: ListTile(
          dense: true,
          selected: this.selected,
          selectedTileColor: p.foreground.withValues(alpha: 0.07),
          selectedColor: p.foreground,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(LxRadius.r200),
          ),
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
          onTap: this.onOpen,
          title: Text(
            this.hit.title,
            style: _titleStyle(context, open: this.selected),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
          subtitle: excerpt == null
              ? null
              : Text.rich(
                  TextSpan(
                    children: [
                      for (final span in excerpt)
                        TextSpan(
                          text: span.text,
                          style: span.mark ? mark : null,
                        ),
                    ],
                  ),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
        ),
      ),
    );
  }
}

/// The marker by a chat in the list, and the status beside its time.
enum ChatMarker {
  /// Its request waits for its home to take it.
  pending("Queued"),

  /// Its turn waits for the user: at a gated call, or for its halted home
  /// to start over.
  you("Waiting for you"),

  /// Its agent is working.
  working("Working");

  const ChatMarker(this.status);

  final String status;

  /// `chat`'s marker, if it has one.
  static ChatMarker? of(ChatSummary chat) => switch (chat.run) {
    // Before `pending`, as a new chat on a halted home waits for the user.
    rs.RunView.halted => ChatMarker.you,
    // A stop waiting for its home counts as work under way.
    rs.RunView.stopping => ChatMarker.working,
    _ when chat.pending => ChatMarker.pending,
    rs.RunView.queued => ChatMarker.pending,
    rs.RunView.idle => null,
    rs.RunView.waitingApproval => ChatMarker.you,
    _ => ChatMarker.working,
  };
}

/// A chat's title in its row where text is thickened: normal unless open, as
/// the web's. Null elsewhere, for the tile's own.
TextStyle? _titleStyle(BuildContext context, {required bool open}) {
  if (!Fonts.thickened) return null;
  final fonts = context.fonts;
  return TextStyle(
    fontVariations: [open ? fonts.weightMedium : fonts.weightNormal],
  );
}

/// "New chat", as the first of the chats.
class NewChatTile extends StatelessWidget {
  const NewChatTile({
    super.key,
    required this.selected,
    required this.onTap,
    this.onIncognito,
  });

  /// A new chat is what is open.
  final bool selected;
  final VoidCallback onTap;

  /// Starts an incognito chat, from a menu at the row's end. None where the
  /// home offers none.
  final VoidCallback? onIncognito;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tile = ListTile(
      dense: true,
      selected: this.selected,
      selectedTileColor: p.foreground.withValues(alpha: 0.07),
      selectedColor: p.foreground,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(LxRadius.r200),
      ),
      contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
      minLeadingWidth: 0,
      horizontalTitleGap: Space.s400,
      onTap: this.onTap,
      leading: const Icon(LxIcons.newChat, size: 18),
      title: Text("New chat", style: _titleStyle(context, open: this.selected)),
      trailing: switch (this.onIncognito) {
        null => null,
        final onIncognito => MoreNewChats(onIncognito: onIncognito),
      },
    );
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s200),
      child: Material(
        type: MaterialType.transparency,
        child: isDesktop
            ? Tooltip(
                message: "New chat (${isApple ? "⌘" : "Ctrl+"}N)",
                excludeFromSemantics: true,
                child: tile,
              )
            : tile,
      ),
    );
  }
}

/// A chat in the list: its title, when it last changed, and whether its
/// agent is working, its turn waits for the user, or its request waits. Its
/// menu renames, exports and deletes it, and shares feedback offering it
/// where the client can send it. An incognito chat has a mask, and its menu
/// only ends it.
class ChatTile extends StatelessWidget {
  const ChatTile({
    super.key,
    required this.chat,
    required this.home,
    this.halt,
    required this.selected,
    required this.onOpen,
    required this.dispatch,
    required this.exportChat,
    required this.sendFeedback,
    required this.erases,
    required this.onEnd,
  });

  final ChatSummary chat;

  /// The home's name, when there is more than one home.
  final String? home;

  /// Why its home halted, while it is halted.
  final HaltView? halt;
  final bool selected;
  final VoidCallback onOpen;

  /// Sends the client a rename or a deletion.
  final ValueChanged<rs.Intent> dispatch;

  /// Saves a chat as a Markdown file that holds `parts`.
  final Future<void> Function(String chat, ExportParts parts) exportChat;

  /// Null where the client can't send feedback.
  final SendFeedback? sendFeedback;

  /// Deleting it erases it, as its dialog then says.
  final bool erases;

  /// Asks whether to end it, for an incognito chat.
  final VoidCallback onEnd;

  Future<void> showMenuAt(BuildContext context, Offset position) async {
    final overlay =
        Overlay.of(context).context.findRenderObject()! as RenderBox;
    final choice = await showMenu<String>(
      context: context,
      position: RelativeRect.fromRect(
        position & Size.zero,
        Offset.zero & overlay.size,
      ),
      items: [
        if (this.chat.incognito)
          const PopupMenuItem(value: "end", child: Text(endIncognitoChat))
        else ...[
          const PopupMenuItem(value: "rename", child: Text("Rename")),
          // Export reads the log, which holds a new chat once its home writes
          // it.
          if (this.chat.held)
            const PopupMenuItem(value: "export", child: Text("Export")),
          if (this.sendFeedback != null)
            PopupMenuItem(value: "feedback", child: Text(feedback.action)),
          const PopupMenuItem(value: "delete", child: Text("Delete")),
        ],
      ],
    );
    if (!context.mounted) return;
    switch (choice) {
      case "end":
        this.onEnd();
      case "rename":
        await renameChat(context, this.dispatch, this.chat.id, this.chat.title);
      case "export":
        await chooseExport(context, this.exportChat, this.chat.id);
      case "feedback":
        final ChatSummary(:id, :title, :held) = this.chat;
        await shareFeedback(
          context,
          this.sendFeedback!,
          chat: (id: id, title: title, held: held),
        );
      case "delete":
        await deleteChat(
          context,
          this.dispatch,
          this.chat.id,
          this.chat.title,
          erases: this.erases,
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final chat = this.chat;
    final marker = ChatMarker.of(chat);
    // A halted run's status is its home's halt, in the core's words.
    final status = chat.run == rs.RunView.halted
        ? this.halt?.title
        : marker?.status;
    final subtitle = [
      ?status,
      date_format.formatRelativeTime(chat.updatedAt),
      ?this.home,
    ].join(" · ");
    final theme = Theme.of(context);
    final density = theme.visualDensity;

    // Its highlight is ink, which the nearest Material paints. The sidebar's
    // color hides the page's, so the tile has its own.
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s200),
      child: GestureDetector(
        onSecondaryTapUp: (details) =>
            this.showMenuAt(context, details.globalPosition),
        onLongPressStart: isDesktop
            ? null
            : (details) => this.showMenuAt(context, details.globalPosition),
        child: Material(
          type: MaterialType.transparency,
          child: ListTile(
            dense: true,
            selected: this.selected,
            selectedTileColor: p.foreground.withValues(alpha: 0.07),
            selectedColor: p.foreground,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(LxRadius.r200),
            ),
            contentPadding: const EdgeInsets.symmetric(horizontal: Space.s300),
            onTap: this.onOpen,
            // Both lines are the title, which a tile centers. A title and a
            // subtitle it sets at fixed baselines, which are low in the
            // shorter row that a desktop's density gives. The row is as high
            // as a dense tile with a subtitle, and its lines as far apart.
            minTileHeight: 64 + density.baseSizeAdjustment.dy,
            title: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              spacing: 5 + density.vertical * 2,
              children: [
                Row(
                  spacing: Space.s200,
                  children: [
                    if (chat.incognito)
                      const IncognitoMask(
                        size: 16,
                        semanticLabel: incognitoChat,
                      ),
                    Flexible(
                      child: Text(
                        chat.title,
                        style: _titleStyle(context, open: this.selected),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ],
                ),
                // Styled as the tile styles a dense subtitle.
                AnimatedDefaultTextStyle(
                  style: theme.listTileTheme.subtitleTextStyle!.copyWith(
                    color: this.selected ? p.foreground : null,
                    fontSize: Fonts.size100,
                  ),
                  duration: kThemeChangeDuration,
                  child: Text(
                    subtitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            ),
            trailing: _markers(
              p,
              unread: chat.unread,
              marker: switch (marker) {
                ChatMarker.pending => Tooltip(
                  message: "Waiting for the chat's home",
                  child: Icon(LxIcons.pending, size: 16, color: p.fgSecondary),
                ),
                ChatMarker.you => Tooltip(
                  message: status ?? ChatMarker.you.status,
                  child: _Dot(color: p.warning),
                ),
                ChatMarker.working => Tooltip(
                  message: "Working",
                  child: Spinner(size: 13),
                ),
                null => null,
              },
            ),
          ),
        ),
      ),
    );
  }
}

/// A chat's markers, if any: a reply the user hasn't seen, in the accent's
/// color, before the marker of its run.
Widget? _markers(LxPalette p, {required bool unread, required Widget? marker}) {
  if (!unread) return marker;
  final dot = Tooltip(
    message: "New reply",
    child: _Dot(color: p.link),
  );
  if (marker == null) return dot;
  return Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      dot,
      const SizedBox(width: Space.s200),
      marker,
    ],
  );
}

/// A small dot, as a chat's marker.
class _Dot extends StatelessWidget {
  const _Dot({required this.color});

  final Color color;

  @override
  Widget build(BuildContext context) => Container(
    width: 8,
    height: 8,
    decoration: BoxDecoration(color: this.color, shape: BoxShape.circle),
  );
}

/// Asks for a chat's new title, and renames it.
Future<void> renameChat(
  BuildContext context,
  ValueChanged<rs.Intent> dispatch,
  String chat,
  String title,
) async {
  final renamed = await showDialog<String>(
    context: context,
    builder: (context) => _RenameDialog(title: title),
  );
  final trimmed = renamed?.trim();
  if (trimmed == null || trimmed.isEmpty || trimmed == title) return;
  dispatch(rs.RenameIntent(chat: chat, title: trimmed));
}

/// "Rename chat": the title, selected, to type over. Pops with the new one.
/// The field's controller lives as long as the dialog, which still draws it
/// as it closes.
class _RenameDialog extends StatefulWidget {
  const _RenameDialog({required this.title});

  final String title;

  @override
  State<_RenameDialog> createState() => _RenameDialogState();
}

class _RenameDialogState extends State<_RenameDialog> {
  late final TextEditingController controller =
      TextEditingController(text: this.widget.title)
        ..selection = TextSelection(
          baseOffset: this.widget.title.length,
          extentOffset: 0,
        );

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final keyboard = MediaQuery.viewInsetsOf(context).bottom;
      final availableHeight = constraints.maxHeight - keyboard;
      final compact =
          AppAlertDialog.usesLargeText(context) &&
          keyboard > 0 &&
          availableHeight < 640;
      // Leave room for both actions on short screens above the keyboard.
      final maxLines = switch (availableHeight) {
        < 300 when compact => 1,
        < 540 when compact => 2,
        _ => 3,
      };
      return FieldDialog(
        title: "Rename chat",
        submitLabel: "Rename",
        onSubmit: () => Navigator.of(context).pop(this.controller.text),
        pinActions: true,
        // Extra width gives the heading room to fit on one line.
        insetPadding: compact
            ? EdgeInsets.symmetric(
                horizontal: ((constraints.maxWidth - 338) / 2).clamp(8.0, 40.0),
                vertical: maxLines == 1 ? 0 : 4,
              )
            : null,
        content: SizedBox(
          width: 380,
          child: TextField(
            controller: this.controller,
            autofocus: true,
            minLines: 1,
            maxLines: maxLines,
            style: maxLines == 1 ? const TextStyle(height: 1.1) : null,
            decoration: maxLines == 1
                ? const InputDecoration(
                    contentPadding: EdgeInsets.symmetric(
                      horizontal: Space.s400,
                      vertical: 4,
                    ),
                  )
                : const InputDecoration(),
            keyboardType: TextInputType.text,
            inputFormatters: [FilteringTextInputFormatter.singleLineFormatter],
            textInputAction: TextInputAction.done,
            onSubmitted: (title) => Navigator.of(context).pop(title),
          ),
        ),
      );
    },
  );
}

/// Asks what the file of chat `chat` holds besides its messages, and has
/// `export` save it, unless the dialog closes without "Export".
Future<void> chooseExport(
  BuildContext context,
  Future<void> Function(String chat, ExportParts parts) export,
  String chat,
) async {
  final parts = await showDialog<ExportParts>(
    context: context,
    builder: (context) => const _ExportDialog(),
  );
  if (parts != null) await export(chat, parts);
}

/// "Export chat": a checkbox for each part a chat's file can hold besides its
/// messages, none ticked as it opens. Pops with the parts ticked on "Export",
/// which has the focus, so that Enter takes it.
class _ExportDialog extends StatefulWidget {
  const _ExportDialog();

  @override
  State<_ExportDialog> createState() => _ExportDialogState();
}

class _ExportDialogState extends State<_ExportDialog> {
  bool thinking = false;
  bool tools = false;
  bool instructions = false;
  bool details = false;

  @override
  Widget build(BuildContext context) => AppAlertDialog(
    title: const Text("Export chat"),
    content: SizedBox(
      width: 380,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text("The file holds your messages and the agent's answers."),
          const SizedBox(height: Space.s400),
          Semantics(
            header: true,
            child: Text(
              "Also include",
              style: context.fonts.fontUI.copyWith(
                color: LxPalette.of(context).foreground,
                fontSize: Fonts.size200,
                fontVariations: [context.fonts.weightMedium],
              ),
            ),
          ),
          const SizedBox(height: Space.s100),
          _ExportPart(
            ticked: this.thinking,
            onTick: (ticked) => this.setState(() => this.thinking = ticked),
            name: "Thinking",
            line: "The agent's reasoning.",
          ),
          _ExportPart(
            ticked: this.tools,
            onTick: (ticked) => this.setState(() => this.tools = ticked),
            name: "Tool use",
            line:
                "Each tool the agent used, with its input and result. May "
                "hold the contents of mail and files that the chat read.",
          ),
          _ExportPart(
            ticked: this.instructions,
            onTick: (ticked) => this.setState(() => this.instructions = ticked),
            name: "Model's instructions",
            line:
                "What the computer gives the model before the chat starts: "
                "its instructions and its tools.",
          ),
          _ExportPart(
            ticked: this.details,
            onTick: (ticked) => this.setState(() => this.details = ticked),
            name: "Technical details",
            line:
                "Each step's time and id, each answer's model and token "
                "counts, and how each turn ended.",
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text("Cancel"),
      ),
      FilledButton(
        autofocus: true,
        onPressed: () => Navigator.of(context).pop(
          ExportParts(
            details: this.details,
            instructions: this.instructions,
            thinking: this.thinking,
            tools: this.tools,
          ),
        ),
        style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
        child: const Text("Export"),
      ),
    ],
  );
}

/// One of the export dialog's parts: its checkbox, level with its `name`, and
/// under the name its `line`, in a list tile's styles. A tap anywhere on it
/// ticks or unticks it.
class _ExportPart extends StatelessWidget {
  const _ExportPart({
    required this.ticked,
    required this.onTick,
    required this.name,
    required this.line,
  });

  final bool ticked;
  final ValueChanged<bool> onTick;
  final String name;
  final String line;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tile = ListTileTheme.of(context);
    const gap = Space.s300;
    return MergeSemantics(
      child: InkWell(
        onTap: () => this.onTick(!this.ticked),
        canRequestFocus: false,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s200),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  // The box's tap area overflows its visible square, so that
                  // it starts at the dialog's edge, and the name's line alone
                  // sets the row's height and the two share a centre.
                  SizedBox.square(
                    dimension: Checkbox.width,
                    child: OverflowBox(
                      maxWidth: double.infinity,
                      maxHeight: double.infinity,
                      child: Checkbox(
                        value: this.ticked,
                        onChanged: (ticked) => this.onTick(ticked ?? false),
                      ),
                    ),
                  ),
                  const SizedBox(width: gap),
                  Expanded(
                    child: WholeWords(
                      this.name,
                      style: tile.titleTextStyle ?? theme.textTheme.bodyLarge,
                    ),
                  ),
                ],
              ),
              Padding(
                padding: const EdgeInsets.only(left: Checkbox.width + gap),
                child: WholeWords(
                  this.line,
                  style: tile.subtitleTextStyle ?? theme.textTheme.bodyMedium,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Asks to be sure, and deletes a chat. Only while lexe.bot `erases` deleted
/// chats does the dialog say it is erased, and can't be undone.
Future<void> deleteChat(
  BuildContext context,
  ValueChanged<rs.Intent> dispatch,
  String chat,
  String title, {
  required bool erases,
}) async {
  final confirmed = await confirmForGood(
    context,
    title: "Delete chat?",
    body: erases
        ? "“$title” is erased from all your devices and from lexe.bot's "
              "server, and can't be undone. What the agent did stays done."
        : "“$title” is removed from all your devices. What the agent did "
              "stays done.",
    action: "Delete",
  );
  if (confirmed) dispatch(rs.DeleteIntent(chat: chat));
}

/// The Chats footer's link to Credits.
class CreditsLabel extends StatelessWidget {
  const CreditsLabel({super.key, required this.credits, required this.onTap});

  final ValueListenable<rs.CreditsView?> credits;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.credits,
    builder: (context, credits, _) {
      if (credits == null) return const SizedBox.shrink();
      final p = LxPalette.of(context);
      final target = isDesktop
          ? const ButtonStyle(
              minimumSize: WidgetStatePropertyAll(Size.zero),
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              visualDensity: VisualDensity.standard,
            )
          : phoneIconTarget;
      return Align(
        alignment: Alignment.centerLeft,
        heightFactor: 1,
        widthFactor: 1,
        child: TextButton.icon(
          onPressed: this.onTap,
          style: target.merge(
            TextButton.styleFrom(
              foregroundColor: p.fgSecondary,
              padding: EdgeInsets.symmetric(
                horizontal: Space.s100,
                vertical: isDesktop ? Space.s200 : 0,
              ),
              textStyle: isDesktop
                  ? context.fonts.fontUI.copyWith(fontSize: Fonts.size200)
                  : null,
            ),
          ),
          icon: const Icon(LxIcons.credits, size: 16),
          label: const Text("Credits"),
        ),
      );
    },
  );
}
