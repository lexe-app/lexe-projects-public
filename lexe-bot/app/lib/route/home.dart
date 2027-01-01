// The signed-in app: the chats beside the open chat on a wide screen, or the
// chats with the open chat pushed over them on a phone.

import 'dart:async' show unawaited;
import 'dart:math' show max, min;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:lexe_bot/credits.dart' show checksOnReturn;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/route/chat.dart' show ChatPane, ChatPaneState;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/files.dart' show openFilesPage;
import 'package:lexe_bot/route/menus.dart' show AppMenus, HomeCommands;
import 'package:lexe_bot/route/routines.dart' show openRoutines;
import 'package:lexe_bot/route/settings.dart' show SettingsButton, openSettings;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/route/tabs.dart'
    show ChatWithTabs, PanelForm, editsInPanel, panelForm, pushTabsPage;
import 'package:lexe_bot/store.dart' show ClientStore, SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/tabs.dart' show tabPanelsOf;
import 'package:lexe_bot/widget/chats.dart' show ChatsList, CreditsLabel;
import 'package:lexe_bot/widget/components.dart'
    show LxLogo, Spinner, isApple, isDesktop;
import 'package:lexe_bot/widget/feedback.dart' show feedback, shareFeedback;
import 'package:lexe_bot/widget/incognito.dart' show MoreNewChats;
import 'package:lexe_bot/widget/notices.dart' show NoticeFloorScaffold;
import 'package:lexe_bot/widget/plan.dart' show PlanWelcome;
import 'package:lexe_bot/widget/sync.dart'
    show SyncNote, SyncOfflineLine, SyncRefusedBanner;

typedef _OpenChat = void Function(String? chat, {String? at});

/// Opens Files, as the app's menu and its own buttons do. It opens nothing
/// while an edit in a page over the app has text that isn't saved or a save
/// under way: its user asked for no other file. An edit in the panel beside
/// the chat is asked about first.
void _openFiles(BuildContext context, ClientStore store) {
  final covered = !(ModalRoute.of(context)?.isCurrent ?? true);
  if (covered && editsOf(store).atStake) return;
  unawaited(openFilesPage(context, store));
}

class HomeShell extends StatefulWidget {
  const HomeShell({super.key, required this.store});

  final ClientStore store;

  @override
  State<HomeShell> createState() => _HomeShellState();
}

class _HomeShellState extends State<HomeShell> {
  ClientStore get store => this.widget.store;

  late final AppLifecycleListener lifecycle;

  /// Whether the chats sit beside the open chat, as last built.
  bool wide = false;

  /// Whether they do so in a window too narrow for it, for an edit's sake.
  bool held = false;

  /// The pane beside the chats, which takes the focus to its message box.
  final GlobalKey<ChatPaneState> pane = GlobalKey();

  /// The incognito chats there were as another was asked for, until that one
  /// opens, or its user opens another chat instead.
  Set<String>? starting;

  /// The incognito chat open, if any.
  String? incognito;

  @override
  void initState() {
    super.initState();
    this.store.chat.addListener(this.chatChanged);
    this.lifecycle = AppLifecycleListener(onResume: this.back);
  }

  @override
  void dispose() {
    this.store.chat.removeListener(this.chatChanged);
    this.lifecycle.dispose();
    super.dispose();
  }

  /// Shows an incognito chat that was asked for once it opens. On a desktop
  /// the message box has the focus then, and again once the chat closes, as
  /// the button that ended it is gone.
  void chatChanged() {
    final chat = this.store.chat.value;
    final open = chat?.incognito == null ? null : chat!.id;
    final was = this.incognito;
    if (open == was) return;
    this.incognito = open;

    final form = panelForm(this.context);
    final started = open != null && this.starting?.contains(open) == false;
    if (started) {
      this.starting = null;
      if (form == PanelForm.page) return this.pushChat(open);
    }
    if (!isDesktop || form == PanelForm.page) return;
    if (!started && chat != null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted) return;
      if (ModalRoute.of(this.context)?.isCurrent ?? true) {
        this.pane.currentState?.focusComposer();
      }
    });
  }

  /// Coming back, as from Stripe's page or a wallet, checks what may have
  /// changed meanwhile.
  void back() {
    if (this.store.credits.value case final credits?
        when checksOnReturn(credits)) {
      this.store.dispatch(const rs.CheckPaymentIntent());
    }
  }

  /// Opens `chat`, or a new chat, once an edit of a file in the panel of the
  /// chat it leaves may go.
  void openChat(String? chat, {String? at}) {
    final stays =
        chat != null &&
        chat == this.store.chat.value?.id &&
        panelForm(this.context) == PanelForm.beside;
    this.leave(() => this.showChat(chat, at: at), stays: stays);
  }

  /// Starts an incognito chat on the home that new chats go to, once such an
  /// edit may go.
  void startIncognito() => this.leave(() {
    this.starting = {
      for (final chat in this.store.chats.value)
        if (chat.incognito) chat.id,
    };
    this.store.dispatch(const rs.StartIncognitoIntent());
  });

  /// Does `open`, which opens another chat unless it `stays`, once an edit of
  /// a file in the panel may go.
  void leave(VoidCallback open, {bool stays = false}) {
    if (stays || !editsInPanel(this.store)) return open();
    unawaited(
      editsOf(this.store).mayLeave().then((leaves) {
        if (leaves && this.mounted) open();
      }),
    );
  }

  /// Settings can outlive either layout. Decide whether to push a chat
  /// when the user chooses it, from the shell that survives a resize.
  void showChat(String? chat, {String? at}) {
    this.starting = null;
    this.store.openChat(chat, at: at);
    switch (panelForm(this.context)) {
      case PanelForm.page:
        this.pushChat(chat);
      case PanelForm.cover:
        // Its user chose the chat, not the panel over it.
        if (chat != null) tabPanelsOf(this.store).of(chat).hide();
      case PanelForm.beside:
        break;
    }
  }

  void pushChat(String? chat) {
    final store = this.store;
    Navigator.of(this.context).push(
      MaterialPageRoute(
        builder: (_) => _ChatPage(
          store: store,
          requested: chat,
          // Debug keeps this page. A routine closes it before opening its run.
          onChat: (id) => id == null ? store.openChat(null) : this.openChat(id),
        ),
      ),
    );
  }

  /// Shows the panel again, as a phone does, once the window got too narrow
  /// for one beside the chats. Where an edit had `held` the panel until now,
  /// its chat shows even if the panel went with the edit.
  void narrowed({required bool held}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted || this.wide) return;
      final chat = this.store.chat.value?.id;
      if (chat == null) return;
      final shown = tabPanelsOf(this.store).of(chat).shown;
      if (!shown && !held) return;
      if (!(ModalRoute.of(this.context)?.isCurrent ?? true)) return;
      this.pushChat(chat);
      if (shown) pushTabsPage(this.context, this.store, chat);
    });
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: editsOf(this.store),
      builder: (context, _) => LayoutBuilder(
        builder: (context, constraints) {
          final roomy = constraints.maxWidth >= LxBreakpoints.wide;
          // A narrower window keeps the panel where it is while a file is
          // edited in it, for the edit to live on.
          final wide = roomy || (this.wide && editsInPanel(this.store));
          if (this.wide && !wide) this.narrowed(held: this.held);
          this.wide = wide;
          this.held = wide && !roomy;
          return wide
              ? _WideHome(
                  store: this.store,
                  openChat: this.openChat,
                  startIncognito: this.startIncognito,
                  pane: this.pane,
                  sidebar: roomy,
                )
              : _NarrowHome(
                  store: this.store,
                  openChat: this.openChat,
                  startIncognito: this.startIncognito,
                );
        },
      ),
    );
  }
}

class _WideHome extends StatelessWidget {
  const _WideHome({
    required this.store,
    required this.openChat,
    required this.startIncognito,
    required this.pane,
    required this.sidebar,
  });

  final ClientStore store;
  final _OpenChat openChat;
  final VoidCallback startIncognito;
  final GlobalKey<ChatPaneState> pane;

  /// Whether the chats show, as where they have the room.
  final bool sidebar;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final p = LxPalette.of(context);
    final openChat = this.openChat;
    final commands = HomeCommands(
      newChat: () => openChat(null),
      newIncognito: this.startIncognito,
      settings: () => openSettings(context, store, onChat: openChat),
      routines: () => openRoutines(context, store, onChat: openChat),
      files: () => _openFiles(context, store),
      credits: () => openCredits(context, store),
    );
    return AppMenus(
      store: store,
      commands: commands,
      child: NoticeFloorScaffold(
        body: Row(
          children: [
            if (this.sidebar) ...[
              SizedBox(
                width: 300,
                child: ColoredBox(
                  color: p.sidebar,
                  child: Column(
                    children: [
                      SafeArea(
                        bottom: false,
                        child: _SidebarHeader(onFiles: commands.files),
                      ),
                      Expanded(
                        child: ValueListenableBuilder(
                          valueListenable: store.chat,
                          builder: (context, chat, _) => ChatsList(
                            store: store,
                            selected: chat?.id,
                            padding: const EdgeInsets.only(bottom: Space.s400),
                            onOpen: openChat,
                            onNewChat: commands.newChat,
                            onNewIncognito: commands.newIncognito,
                            onHome: (home) => openSettings(
                              context,
                              store,
                              onChat: openChat,
                              homeOf: home,
                            ),
                          ),
                        ),
                      ),
                      _SidebarFooter(store: store, commands: commands),
                    ],
                  ),
                ),
              ),
              VerticalDivider(width: 1, color: p.border),
            ],
            Expanded(
              key: const ValueKey("chat"),
              child: ChatWithTabs(
                store: store,
                onComposer: () => this.pane.currentState?.focusComposer(),
                child: ChatPane(key: this.pane, store: store, onChat: openChat),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _SidebarHeader extends StatelessWidget {
  const _SidebarHeader({required this.onFiles});

  final VoidCallback onFiles;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: 56,
    child: Padding(
      padding: const EdgeInsets.only(left: Space.s400, right: Space.s200),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          const Flexible(child: LxLogo()),
          IconButton(
            tooltip: "Files",
            onPressed: this.onFiles,
            icon: const Icon(LxIcons.files, size: 20),
          ),
        ],
      ),
    ),
  );
}

class _SidebarFooter extends StatelessWidget {
  const _SidebarFooter({required this.store, required this.commands});

  final ClientStore store;
  final HomeCommands commands;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: p.border)),
      ),
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s100,
        Space.s200,
        Space.s100,
      ),
      child: SafeArea(
        top: false,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (this.store.sendFeedback case final send?)
              _FeedbackRow(store: this.store, send: send),
            SyncOfflineLine(session: this.store.session),
            Row(
              children: [
                Expanded(
                  child: CreditsLabel(
                    credits: this.store.credits,
                    onTap: this.commands.credits,
                  ),
                ),
                SyncNote(session: this.store.session),
                IconButton(
                  tooltip: "Routines",
                  onPressed: this.commands.routines,
                  icon: const Icon(LxIcons.routines, size: 20),
                ),
                SettingsButton(
                  store: this.store,
                  iconSize: 20,
                  tooltip: isDesktop
                      ? "Settings (${isApple ? "⌘" : "Ctrl+"},)"
                      : "Settings",
                  onPressed: this.commands.settings,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// "Share feedback", muted as the credit below it, which offers the open
/// chat unless it is incognito.
class _FeedbackRow extends StatelessWidget {
  const _FeedbackRow({required this.store, required this.send});

  final ClientStore store;
  final SendFeedback send;

  Future<void> open(BuildContext context) {
    final chat = this.store.chat.value;
    return shareFeedback(
      context,
      this.send,
      chat: chat == null || chat.incognito != null
          ? null
          : (id: chat.id, title: chat.title, held: chat.held),
    );
  }

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerLeft,
    // The sidebar's color hides the page's ink, so the row has its own.
    child: Material(
      type: MaterialType.transparency,
      child: Semantics(
        container: true,
        button: true,
        child: InkWell(
          onTap: () => this.open(context),
          borderRadius: BorderRadius.circular(LxRadius.r200),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: Space.s100,
              vertical: Space.s200,
            ),
            child: Text(
              feedback.action,
              style: context.fonts.fontUI.copyWith(
                color: LxPalette.of(context).fgSecondary,
                fontSize: Fonts.size200,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

/// A phone: the chats, from which a chat is pushed.
class _NarrowHome extends StatelessWidget {
  const _NarrowHome({
    required this.store,
    required this.openChat,
    required this.startIncognito,
  });

  final ClientStore store;
  final _OpenChat openChat;
  final VoidCallback startIncognito;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final p = LxPalette.of(context);
    final openChat = this.openChat;
    final commands = HomeCommands(
      newChat: () => openChat(null),
      newIncognito: this.startIncognito,
      settings: () => openSettings(context, store, onChat: openChat),
      routines: () => openRoutines(context, store, onChat: openChat),
      files: () => _openFiles(context, store),
      credits: () => openCredits(context, store),
    );
    return AppMenus(
      store: store,
      commands: commands,
      child: Scaffold(
        backgroundColor: p.sidebar,
        appBar: AppBar(
          backgroundColor: p.sidebar,
          title: const LxLogo(),
          actions: [
            IconButton(
              tooltip: "Routines",
              onPressed: commands.routines,
              icon: const Icon(LxIcons.routines),
            ),
            IconButton(
              tooltip: "Files",
              onPressed: commands.files,
              icon: const Icon(LxIcons.files),
            ),
            SettingsButton(store: store, onPressed: commands.settings),
            const SizedBox(width: Space.s100),
          ],
        ),
        body: LayoutBuilder(
          builder: (context, room) => Column(
            children: [
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: min(
                    room.maxHeight,
                    max(
                      room.maxHeight / 2,
                      SyncRefusedBanner.leastHeight(context),
                    ),
                  ),
                ),
                child: SyncRefusedBanner(
                  session: store.session,
                  onSignOut: () => confirmSignOut(context, store),
                ),
              ),
              Expanded(
                child: ChatsList(
                  store: store,
                  padding: const EdgeInsets.only(bottom: 96),
                  onOpen: openChat,
                  onHome: (home) => openSettings(
                    context,
                    store,
                    onChat: openChat,
                    homeOf: home,
                  ),
                  plan: PlanWelcome(store: store),
                ),
              ),
            ],
          ),
        ),
        bottomNavigationBar: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              Space.s200,
              Space.s400,
              Space.s200,
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                SyncOfflineLine(session: store.session),
                OverflowBar(
                  alignment: MainAxisAlignment.spaceBetween,
                  spacing: Space.s300,
                  overflowSpacing: Space.s100,
                  children: [
                    CreditsLabel(
                      credits: store.credits,
                      onTap: commands.credits,
                    ),
                    SyncNote(session: store.session),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        ValueListenableBuilder(
                          valueListenable: store.homes,
                          builder: (context, _, _) => store.offersIncognito
                              ? MoreNewChats(onIncognito: commands.newIncognito)
                              : const SizedBox.shrink(),
                        ),
                        Flexible(
                          child: FilledButton.icon(
                            onPressed: commands.newChat,
                            style: FilledButton.styleFrom(
                              minimumSize: const Size(0, 48),
                              padding: const EdgeInsets.symmetric(
                                horizontal: Space.s500,
                                vertical: Space.s400,
                              ),
                              shape: const StadiumBorder(),
                            ),
                            icon: const Icon(
                              LxIcons.newChat,
                              size: Fonts.size300,
                            ),
                            label: const Text("New chat"),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// A phone's chat page. Until the chat it was opened for arrives, it shows
/// that chat loading rather than the one open before; going back closes it.
/// It closes by itself once the incognito chat it shows ends.
class _ChatPage extends StatefulWidget {
  const _ChatPage({
    required this.store,
    required this.requested,
    required this.onChat,
  });

  final ValueChanged<String?> onChat;

  final ClientStore store;

  /// None for a new chat.
  final String? requested;

  @override
  State<_ChatPage> createState() => _ChatPageState();
}

class _ChatPageState extends State<_ChatPage> {
  late String? waitingFor = this.widget.requested;

  /// The incognito chat it shows, if any.
  String? incognito;

  @override
  void initState() {
    super.initState();
    this.widget.store.chats.addListener(this.chatsChanged);
  }

  @override
  void dispose() {
    this.widget.store.chats.removeListener(this.chatsChanged);
    super.dispose();
  }

  void chatsChanged() {
    final chat = this.incognito;
    final chats = this.widget.store.chats.value;
    if (chat == null || chats.any((listed) => listed.id == chat)) return;
    this.incognito = null;
    final route = ModalRoute.of(this.context)!;
    final navigator = Navigator.of(this.context);
    if (route.isCurrent) return navigator.pop();
    if (route.isActive) navigator.removeRoute(route);
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final back = IconButton(
      tooltip: "Chats",
      onPressed: () => Navigator.of(context).maybePop(),
      icon: Icon(LxIcons.back),
    );
    // On widening, uncover the sidebar once any pages above us close.
    final wide = MediaQuery.sizeOf(context).width >= LxBreakpoints.wide;
    if (wide && ModalRoute.isCurrentOf(context) == true) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.mounted && ModalRoute.of(context)!.isCurrent) {
          Navigator.of(context).maybePop();
        }
      });
    }
    return PopScope(
      onPopInvokedWithResult: (didPop, _) {
        if (didPop && !wide) store.dispatch(const rs.OpenChatIntent());
      },
      child: NoticeFloorScaffold(
        body: SafeArea(
          bottom: false,
          child: ValueListenableBuilder(
            valueListenable: store.chat,
            builder: (context, chat, _) {
              if (this.waitingFor != null && chat?.id != this.waitingFor) {
                return Column(
                  children: [
                    Container(
                      height: 56,
                      alignment: Alignment.centerLeft,
                      padding: const EdgeInsets.only(left: Space.s100),
                      decoration: BoxDecoration(
                        border: Border(bottom: BorderSide(color: p.border)),
                      ),
                      child: back,
                    ),
                    const Expanded(child: Center(child: Spinner(size: 22))),
                  ],
                );
              }
              this.waitingFor = null;
              this.incognito = chat?.incognito == null ? null : chat!.id;
              return ChatPane(
                store: store,
                leading: back,
                onChat: this.widget.onChat,
              );
            },
          ),
        ),
      ),
    );
  }
}
