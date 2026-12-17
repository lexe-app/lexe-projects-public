// The list of chats, with the homes and the credit: the sidebar on a wide
// screen, and the first page on a phone.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatSummary,
        CreditsView,
        HaltView,
        HitsSearchView,
        OffSearchView,
        SearchHit,
        SearchingSearchView;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lexe_bot/credits.dart'
    show creditLine, freeTimeEnding, planWanted;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show SectionLabel, Spinner, confirmForGood, isApple, isDesktop;
import 'package:lexe_bot/widget/homes.dart'
    show HomeTile, haltOf, restartToUpdate, showPairDialog;
import 'package:lexe_bot/widget/sync.dart' show erasesDeleted, inFirstSync;
import 'package:lexe_bot/widget/verified.dart' show VerifiedLine, verifiedCheck;

/// Opens chat `chat`, at block `at` if given, as a search hit opens its
/// message.
typedef OpenChat = void Function(String chat, {String? at});

/// The homes, then the chats, newest first, or while the search has words,
/// the chats it found.
class ChatsList extends StatelessWidget {
  const ChatsList({
    super.key,
    required this.store,
    required this.onOpen,
    required this.onCredits,
    required this.onDisk,
    required this.onVerification,
    this.onNewChat,
    this.selected,
    this.plan,
    this.padding = EdgeInsets.zero,
  });

  final ClientStore store;

  /// Opens a chat.
  final OpenChat onOpen;

  /// Opens the credit page.
  final VoidCallback onCredits;

  /// Opens Settings at the disk of the home given.
  final ValueChanged<String> onDisk;

  /// Opens Verification, from the cloud home's verified line.
  final VoidCallback onVerification;

  /// Starts a new chat, from a row above the chats. None on a phone, whose
  /// button for it is at the bottom of the page.
  final VoidCallback? onNewChat;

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
        final plan = planWanted(credits) == null ? null : this.plan;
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
                  const SectionLabel("HOMES"),
                  for (final home in homes)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: Space.s200,
                      ),
                      child: HomeTile(
                        home: home,
                        credits: credits,
                        dispatch: store.dispatch,
                        onPair: () => showPairDialog(context, store, home.id),
                        onCredits: this.onCredits,
                        onUpdate: () =>
                            restartToUpdate(context, store, home.id),
                        onDisk: () => this.onDisk(home.id),
                        verified: switch (verifiedCheck(
                          store.settings.value,
                          home,
                        )) {
                          final check? => VerifiedLine(
                            check: check,
                            onTap: this.onVerification,
                            short: true,
                          ),
                          null => null,
                        },
                        dense: true,
                      ),
                    ),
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
                          "More chats match: add a word to narrow them.",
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
                  ),
                ),
              if (chats.isNotEmpty)
                SliverPadding(
                  padding: this.padding.copyWith(top: 0),
                  sliver: SliverList.builder(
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
                      erases: erases,
                    ),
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
      style: Fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgTertiary,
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
          style: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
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
    _ when chat.pending => ChatMarker.pending,
    rs.RunView.queued => ChatMarker.pending,
    rs.RunView.idle => null,
    rs.RunView.waitingApproval => ChatMarker.you,
    _ => ChatMarker.working,
  };
}

/// "New chat", as the first of the chats.
class NewChatTile extends StatelessWidget {
  const NewChatTile({super.key, required this.selected, required this.onTap});

  /// A new chat is what is open.
  final bool selected;
  final VoidCallback onTap;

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
      title: const Text("New chat"),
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
/// menu renames and deletes it.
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
    required this.erases,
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

  /// Saves a chat as a Markdown file.
  final Future<void> Function(String chat) exportChat;

  /// Deleting it erases it, as its dialog then says.
  final bool erases;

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
        const PopupMenuItem(value: "rename", child: Text("Rename")),
        // Export reads the log, which holds a new chat once its home writes it.
        if (this.chat.held)
          const PopupMenuItem(value: "export", child: Text("Export")),
        const PopupMenuItem(value: "delete", child: Text("Delete")),
      ],
    );
    if (!context.mounted) return;
    switch (choice) {
      case "rename":
        await renameChat(context, this.dispatch, this.chat.id, this.chat.title);
      case "export":
        await this.exportChat(this.chat.id);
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
            title: Text(
              chat.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              subtitle,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            trailing: switch (marker) {
              ChatMarker.pending => Tooltip(
                message: "Waits for its home",
                child: Icon(LxIcons.pending, size: 16, color: p.fgTertiary),
              ),
              ChatMarker.you => Tooltip(
                message: status ?? ChatMarker.you.status,
                child: Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(
                    color: p.warning,
                    shape: BoxShape.circle,
                  ),
                ),
              ),
              ChatMarker.working => Tooltip(
                message: "lexe.bot is working",
                child: Spinner(size: 13),
              ),
              null => null,
            },
          ),
        ),
      ),
    );
  }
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
          baseOffset: 0,
          extentOffset: this.widget.title.length,
        );

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text("Rename chat"),
    content: SizedBox(
      width: 380,
      child: TextField(
        controller: this.controller,
        autofocus: true,
        onSubmitted: (title) => Navigator.of(context).pop(title),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text("Cancel"),
      ),
      FilledButton(
        onPressed: () => Navigator.of(context).pop(this.controller.text),
        style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
        child: const Text("Rename"),
      ),
    ],
  );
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
        ? "“$title” is erased from your devices and our servers. This can't "
              "be undone. What its agent did on the computer stays."
        : "“$title” disappears from your devices. What its agent did on the "
              "computer stays.",
    action: "Delete",
  );
  if (confirmed) dispatch(rs.DeleteIntent(chat: chat));
}

/// The account's credit, as `12,340 credits`, or why it is out, in the
/// error color; a tap does `onTap`, such as opening the credit page.
class CreditsLabel extends StatelessWidget {
  const CreditsLabel({super.key, required this.credits, this.onTap});

  final ValueListenable<CreditsView?> credits;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: this.credits,
      builder: (context, credits, _) {
        if (credits == null) return const SizedBox.shrink();
        final color = credits.outOfCredit ? p.error : p.fgSecondary;
        final label = Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(LxIcons.credits, size: 16, color: color),
            const SizedBox(width: Space.s100),
            Flexible(
              child: Text(
                creditLine(credits),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Fonts.fontUI.copyWith(
                  color: color,
                  fontSize: Fonts.size200,
                  fontFeatures: [Fonts.featTabularNumbers],
                ),
              ),
            ),
          ],
        );
        final onTap = this.onTap;
        if (onTap == null) return label;
        return Align(
          alignment: Alignment.centerLeft,
          heightFactor: 1,
          child: InkWell(
            onTap: onTap,
            borderRadius: BorderRadius.circular(LxRadius.r200),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s100,
                vertical: Space.s200,
              ),
              child: label,
            ),
          ),
        );
      },
    );
  }
}

/// In the last days of a plan Lexe gave, the line that says when it ends, by
/// the credit line; a tap does `onTap`, such as opening the credit page.
class FreeTimeEnding extends StatelessWidget {
  const FreeTimeEnding({super.key, required this.credits, required this.onTap});

  final ValueListenable<CreditsView?> credits;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: this.credits,
      builder: (context, credits, _) {
        final words = freeTimeEnding(credits?.plan);
        if (words == null) return const SizedBox.shrink();
        return Align(
          alignment: Alignment.centerLeft,
          child: InkWell(
            onTap: this.onTap,
            borderRadius: BorderRadius.circular(LxRadius.r200),
            child: Padding(
              padding: const EdgeInsets.all(Space.s100),
              child: Text(
                words,
                style: Fonts.fontUI.copyWith(
                  color: p.foreground,
                  fontSize: Fonts.size200,
                  height: 1.4,
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
