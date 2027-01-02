// The open chat, or a new one: its header, its blocks and the composer.

import 'dart:async' show unawaited;
import 'dart:math' show max, min;
import 'dart:ui' show BoxHeightStyle;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChatView,
        CreditsView,
        ErrorKind,
        ErrorView,
        ExportParts,
        FailedHomeState,
        HaltedHomeState,
        HomeKind,
        HomeView,
        NextComputer,
        NoComputerHomeState,
        OfflineHomeState,
        OfflineSyncState,
        OnlineHomeState,
        OpeningNewChatView,
        PlainNewChatView,
        RefusedSyncState,
        RunView,
        SyncState,
        UnpairedHomeState,
        UnreachableHomeState,
        WaitingNewChatView,
        WakingHomeState;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart'
    show
        BoxHitTestResult,
        BoxParentData,
        FlexParentData,
        RenderFlex,
        RenderParagraph,
        RenderProxyBox,
        RenderShiftedBox;
import 'package:lexe_bot/connections.dart' show startsAgain;
import 'package:lexe_bot/credits.dart' show freeTimeLine;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/files.dart' show parentPath;
import 'package:lexe_bot/level.dart' show readers;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/desktop_view.dart' show openDesktopView;
import 'package:lexe_bot/route/live_view.dart' show openLiveView;
import 'package:lexe_bot/route/settings.dart'
    show openSettings, openVerification;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/route/tabs.dart' show TabsButton, openTab, showTabs;
import 'package:lexe_bot/store.dart' show ClientStore, SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/block_list.dart'
    show BlockListView, BlockListViewState;
import 'package:lexe_bot/widget/blocks.dart'
    show BlockActions, CreditCallout, ErrorCallout, SendWait, onItsWay;
import 'package:lexe_bot/widget/chats.dart'
    show chooseExport, deleteChat, renameChat;
import 'package:lexe_bot/widget/components.dart'
    show
        LxLogo,
        ReadableWidth,
        Spinner,
        Waited,
        announce,
        isDesktop,
        phoneIconTarget,
        textHeight,
        textWidths;
import 'package:lexe_bot/widget/composer.dart'
    show Composer, ComposerState, sendMessage;
import 'package:lexe_bot/widget/connections.dart' show ConnectFlowStatus;
import 'package:lexe_bot/widget/credit_status.dart'
    show
        CloudComputerNotice,
        CreditLimit,
        CreditStatus,
        blockedCredits,
        cloudComputerSpent;
import 'package:lexe_bot/widget/drop.dart' show DashedOutline, FileDrop;
import 'package:lexe_bot/widget/feedback.dart' show feedback, shareFeedback;
import 'package:lexe_bot/widget/homes.dart'
    show
        FailedWakeNotice,
        HaltNotice,
        HomeDot,
        UnreachableNotice,
        computerDeleted,
        haltOf,
        homeStatus,
        newChatLead,
        offeredWake,
        unreachableWords,
        waitedFor,
        wakeNote;
import 'package:lexe_bot/widget/incognito.dart'
    show
        IncognitoMask,
        IncognitoWelcome,
        endIncognito,
        endIncognitoChat,
        explainIncognito,
        incognitoChat;
import 'package:lexe_bot/widget/level.dart' show levelIcon, showWhoCanRead;
import 'package:lexe_bot/widget/notices.dart' show NoticeFloorScaffold;
import 'package:lexe_bot/widget/opening.dart'
    show ConnectLine, OpeningMessage, drawnOpening, openingOf;
import 'package:lexe_bot/widget/shared_link.dart'
    show openChatLinks, sharedLinks;
import 'package:lexe_bot/widget/snapshot.dart' show openSnapshot;
import 'package:lexe_bot/widget/sync.dart'
    show SyncRefusedBanner, erasesDeleted, inFirstSync, syncOf;
import 'package:lexe_bot/widget/verified.dart' show HostFailedLine, hostFailed;

/// The open chat, or a new chat's welcome when none is open.
class ChatPane extends StatefulWidget {
  const ChatPane({super.key, required this.store, this.leading, this.onChat});

  final ClientStore store;

  /// Opens a chat from Settings after any change in layout or route.
  final ValueChanged<String?>? onChat;

  /// Before the title, such as a phone's back button.
  final Widget? leading;

  @override
  State<ChatPane> createState() => ChatPaneState();
}

/// Keeps the pane's editing, scrolling and visibility state.
class ChatPaneState extends State<ChatPane> {
  /// The user message being edited.
  String? editing;

  /// The composer, which attaches files dropped on the chat.
  final GlobalKey<ComposerState> composer = GlobalKey();

  /// The block list, which goes to its end as the user sends.
  final GlobalKey<BlockListViewState> list = GlobalKey();

  /// Says when the app comes to the foreground or leaves it.
  late final AppLifecycleListener lifecycle;

  /// Whether the app is in the foreground, as its lifecycle last said.
  bool foreground = true;

  /// Whether the pane is on screen: under no page, though maybe a dialog.
  bool onstage = true;

  /// The chat this pane last told the client that the user can see.
  String? viewing;

  /// The ID of the last snapshot review opened by this pane.
  String? shownSnapshot;

  @override
  void initState() {
    super.initState();
    this.lifecycle = AppLifecycleListener(onStateChange: this.lifecycleChanged);
    this.widget.store.chat
      ..addListener(this.tellViewing)
      ..addListener(this.showSnapshot);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The navigator stops the tickers of what a page covers.
    this.onstage = TickerMode.valuesOf(this.context).enabled;
    // After the frame, as what the client then sends may change the views.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) this.tellViewing();
    });
  }

  @override
  void dispose() {
    this.lifecycle.dispose();
    this.widget.store.chat
      ..removeListener(this.tellViewing)
      ..removeListener(this.showSnapshot);
    if (this.viewing != null) {
      this.widget.store.viewing(this, null);
    }
    super.dispose();
  }

  /// Gives the message box the focus, if there is one.
  void focusComposer() => this.composer.currentState?.focusNode.requestFocus();

  void onEdit(String? key) => this.setState(() => this.editing = key);

  void showSnapshot() {
    final store = this.widget.store;
    final review = store.chat.value?.snapshot;
    if (review == null || review.id == this.shownSnapshot) return;
    this.shownSnapshot = review.id;
    unawaited(openSnapshot(this.context, store, review.id));
  }

  void lifecycleChanged(AppLifecycleState state) {
    final foreground = switch (state) {
      AppLifecycleState.resumed => true,
      AppLifecycleState.hidden ||
      AppLifecycleState.paused ||
      AppLifecycleState.detached => false,
      AppLifecycleState.inactive => null,
    };
    if (foreground == null) return;
    this.foreground = foreground;
    this.tellViewing();
  }

  /// Tells the client which chat the user can see, if that changed, so that
  /// it reads its replies: the open chat, while the pane is on screen and
  /// the app in the foreground.
  void tellViewing() {
    final open = this.widget.store.chat.value?.id;
    final viewing = this.foreground && this.onstage ? open : null;
    if (viewing == this.viewing) return;
    this.viewing = viewing;
    this.widget.store.viewing(this, viewing);
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    return ValueListenableBuilder(
      valueListenable: store.chat,
      builder: (context, chat, _) => FileDrop(
        onDrop: (dropped) => unawaited(
          this.composer.currentState?.take(
            dropped.files,
            folders: dropped.folders,
          ),
        ),
        builder: (context, dragging, child) => Stack(
          fit: StackFit.expand,
          children: [
            child,
            if (dragging && this.composer.currentState != null)
              _DropNote(images: chat?.incognito != null),
          ],
        ),
        child: CustomMultiChildLayout(
          delegate: _ChatPaneLayout(
            session: store.session,
            leastWarning: SyncRefusedBanner.leastHeight(context),
            warningWithButton: SyncRefusedBanner.heightWithButton(context),
            onControls: NoticeFloorScaffold.floorOf(context),
          ),
          children: [
            LayoutId(
              id: _ChatPart.header,
              child: ChatHeader(
                store: store,
                chat: chat,
                leading: this.widget.leading,
              ),
            ),
            LayoutId(
              id: _ChatPart.banner,
              child: SyncRefusedBanner(
                session: store.session,
                onSignOut: () => confirmSignOut(context, store),
              ),
            ),
            LayoutId(
              id: _ChatPart.body,
              child: chat == null
                  ? NewChatWelcome(store: store)
                  // A message waiting to be sent says what it waits for.
                  : ListenableBuilder(
                      listenable: Listenable.merge([
                        store.homes,
                        store.models,
                        store.settings,
                        store.credits,
                        store.session,
                        if (chat.incognito != null) store.blocks,
                      ]),
                      builder: (context, _) =>
                          chat.incognito != null && store.blocks.length == 0
                          ? const IncognitoWelcome()
                          : BlockListView(
                              key: this.list,
                              blocks: store.blocks,
                              editing: this.editing,
                              jump: store.jump,
                              head: _HostFailedHead(
                                store: store,
                                home: chat.home,
                              ),
                              actions: BlockActions(
                                dispatch: store.dispatch,
                                onFork: (fork) => unawaited(_fork(store, fork)),
                                connections: store,
                                sendHeld: () =>
                                    store.chat.value?.id != chat.id ||
                                    store.sendHold(chat.id) != null,
                                send: (text) {
                                  if (chat.incognito != null) {
                                    final composer = this.composer.currentState;
                                    unawaited(composer?.answer(text));
                                    return;
                                  }
                                  store.dispatch(
                                    rs.SendIntent(chat: chat.id, text: text),
                                  );
                                  this.list.currentState?.toBottom();
                                },
                                goOn: () {
                                  store.dispatch(
                                    rs.ContinueIntent(chat: chat.id),
                                  );
                                  this.list.currentState?.toBottom();
                                },
                                picture: store.picture,
                                attached: store.attached,
                                report: store.reportReply,
                                blocks: store.blocks,
                                models: store.models,
                                homes: store.homes,
                                settings: store.settings,
                                shares: sharedLinks(store.session.value),
                                sharesSnapshots:
                                    chat.incognito == null &&
                                    store.home(chat.home)?.sharesSnapshots ==
                                        true,
                                modelName: store.modelName,
                                chat: chat.id,
                                incognito: chat.incognito != null,
                                chatModel: chat.model,
                                run: chat.run,
                                sending: sendWait(
                                  chat,
                                  store.home(chat.home),
                                  store.readCredit,
                                  syncOf(store.session.value)?.state,
                                ),
                                onEdit: this.onEdit,
                                onCredits: () => openCredits(context, store),
                                onMemory: () => openSettings(
                                  context,
                                  store,
                                  onChat: this.widget.onChat ?? store.openChat,
                                  memoryOf: chat.home,
                                ),
                                onAbout: () => openSettings(
                                  context,
                                  store,
                                  onChat: this.widget.onChat ?? store.openChat,
                                  about: true,
                                ),
                                onFile: (path, {folder = false}) => openTab(
                                  context,
                                  store,
                                  chat: chat.id,
                                  place: (
                                    home: chat.home,
                                    folder: folder ? path : parentPath(path),
                                    file: folder ? null : path,
                                    trash: false,
                                  ),
                                ),
                                onBrowser: ({required control}) => openLiveView(
                                  context,
                                  store,
                                  chat: chat.id,
                                  home: chat.home,
                                  control: control,
                                ),
                              ),
                            ),
                    ),
            ),
            LayoutId(
              id: _ChatPart.controls,
              child: ListenableBuilder(
                listenable: Listenable.merge([
                  store.homes,
                  store.credits,
                  store.session,
                ]),
                builder: (context, _) {
                  final credits = store.readCredit;
                  final home = chat == null
                      ? store.selectedHome
                      : store.home(chat.home);
                  final sync = syncOf(store.session.value)?.state;
                  final blocked = blockedCredits(credits, home);
                  final summary = credits?.summary;
                  final wait = chat == null || blocked != null
                      ? null
                      : creditWait(chat, home, credits);
                  final unreachable = chat == null
                      ? null
                      : unreachableWait(chat, home);
                  final failed = chat == null
                      ? null
                      : wakeFailure(chat, home, sync);
                  final note = chat == null ? null : waitNote(chat, home, sync);
                  final composes = credits != null && blocked == null;
                  final spent =
                      chat != null && cloudComputerSpent(home, summary);
                  final seesPlan = summary?.action == rs.CreditsAction.seePlan;
                  final halted = haltOf(home);
                  final stops = chat != null && canStop(chat, home);
                  if (wait == null &&
                      unreachable == null &&
                      failed == null &&
                      note == null &&
                      !composes &&
                      halted == null &&
                      (chat == null || blocked == null)) {
                    return const SizedBox.shrink();
                  }
                  return SafeArea(
                    top: false,
                    child: LayoutBuilder(
                      builder: (context, room) {
                        final compact = _compacts(
                          context,
                          room.maxWidth,
                          chat: chat?.id,
                        );
                        final padding = EdgeInsets.fromLTRB(
                          Space.s300,
                          compact ? Space.s100 : Space.s200,
                          Space.s300,
                          compact ? Space.s200 : Space.s300,
                        );
                        final composer = Composer(
                          key: this.composer,
                          store: store,
                          chat: chat?.id,
                          opening:
                              chat == null && !inFirstSync(store.session.value)
                              ? drawnOpening(home)
                              : null,
                          run: stops ? chat.run : null,
                          onChat: this.widget.onChat,
                          onSend: () => this.list.currentState?.toBottom(),
                          compact: compact,
                          // Focus makes a new computer for a home whose
                          // computer was deleted, so the composer there
                          // waits for the user to focus it.
                          autofocus:
                              isDesktop && home?.state is! NoComputerHomeState,
                        );
                        final controls = Padding(
                          padding: padding,
                          child: SingleChildScrollView(
                            primary: false,
                            reverse: true,
                            child: ReadableWidth(
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  if (wait != null)
                                    Padding(
                                      padding: const EdgeInsets.only(
                                        bottom: Space.s200,
                                      ),
                                      child: CreditCallout(
                                        message: wait,
                                        onCredits: () =>
                                            openCredits(context, store),
                                      ),
                                    ),
                                  if (unreachable != null)
                                    Padding(
                                      padding: const EdgeInsets.only(
                                        bottom: Space.s200,
                                      ),
                                      child: SizedBox(
                                        width: double.infinity,
                                        child: ErrorCallout(
                                          child: UnreachableNotice(
                                            name: home!.name,
                                            words: unreachable,
                                          ),
                                        ),
                                      ),
                                    ),
                                  if (failed != null)
                                    Padding(
                                      padding: const EdgeInsets.only(
                                        bottom: Space.s200,
                                      ),
                                      child: SizedBox(
                                        width: double.infinity,
                                        child: ErrorCallout(
                                          child: FailedWakeNotice(
                                            name: home!.name,
                                            why: failed.message,
                                            onWake:
                                                offeredWake(home, credits) ==
                                                    null
                                                ? null
                                                : () => store.dispatch(
                                                    rs.WakeIntent(
                                                      home: home.id,
                                                    ),
                                                  ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  if (note != null)
                                    Padding(
                                      padding: const EdgeInsets.only(
                                        bottom: Space.s200,
                                      ),
                                      child: SizedBox(
                                        width: double.infinity,
                                        child: Text(
                                          note,
                                          style: context.fonts.fontUI.copyWith(
                                            color: LxPalette.of(
                                              context,
                                            ).fgSecondary,
                                            fontSize: Fonts.size100,
                                          ),
                                        ),
                                      ),
                                    ),
                                  if (home case HomeView(
                                    :final id,
                                    state: HaltedHomeState(:final halt),
                                  ))
                                    SizedBox(
                                      width: double.infinity,
                                      child: ErrorCallout(
                                        child: HaltNotice(
                                          home: id,
                                          halt: halt,
                                          dispatch: store.dispatch,
                                        ),
                                      ),
                                    )
                                  else if (chat != null && blocked != null)
                                    CreditLimit(
                                      summary: blocked,
                                      store: store,
                                      height: compact
                                          ? CreditStatus.twoLines(context) +
                                                Composer.compactHeight(context)
                                          : null,
                                      onStop: stops
                                          ? () => store.dispatch(
                                              rs.StopIntent(chat: chat.id),
                                            )
                                          : null,
                                    )
                                  else if (composes) ...[
                                    if (spent)
                                      Padding(
                                        padding: EdgeInsets.only(
                                          bottom: compact ? Space.s200 : 0,
                                        ),
                                        child: CloudComputerNotice(
                                          store: store,
                                          showPlan: seesPlan,
                                          compact: compact,
                                        ),
                                      ),
                                    // The notice takes the balance's room when
                                    // compact, unless only the balance warns
                                    // that credit is low.
                                    if (summary != null &&
                                        summary.standing
                                            is! rs.OutCreditsStanding &&
                                        !(compact &&
                                            spent &&
                                            (seesPlan ||
                                                summary.standing
                                                    is! rs.LowCreditsStanding)))
                                      ConstrainedBox(
                                        constraints: BoxConstraints(
                                          maxHeight: max(
                                            0.0,
                                            room.maxHeight - padding.vertical,
                                          ),
                                        ),
                                        child: CreditStatus(
                                          summary: summary,
                                          store: store,
                                          composer: composer,
                                          yields: sync is RefusedSyncState,
                                          maxLinesWithRefill: isDesktop
                                              ? null
                                              : 2,
                                        ),
                                      )
                                    else
                                      composer,
                                  ],
                                ],
                              ),
                            ),
                          ),
                        );
                        // A small phone's keyboard leaves too little room for
                        // both the controls and a message being edited.
                        final yields =
                            !isDesktop &&
                            this.editing != null &&
                            room.maxHeight <
                                3 * Composer.compactHeight(context);
                        return Offstage(offstage: yields, child: controls);
                      },
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Whether the controls of `chat`, or of a new chat, take their compact
/// layout in a pane this wide.
bool _compacts(BuildContext context, double width, {required String? chat}) =>
    !isDesktop &&
    Composer.hintWraps(context, width - 2 * Space.s300, chat: chat);

/// The children laid out by [_ChatPaneLayout].
enum _ChatPart { header, banner, body, controls }

/// Caps the controls during keyboard motion without rebuilding the chat.
class _ChatPaneLayout extends MultiChildLayoutDelegate {
  _ChatPaneLayout({
    required this.session,
    required this.leastWarning,
    required this.warningWithButton,
    required this.onControls,
  }) : super(relayout: session);

  final ValueListenable<rs.SessionView?> session;

  /// The room that the sync warning keeps while it shows.
  final double leastWarning;

  /// The room in which the warning shows its button without scrolling.
  final double warningWithButton;

  /// Takes the controls' height, which notices keep clear of.
  final ValueChanged<double>? onControls;

  @override
  void performLayout(Size size) {
    final width = BoxConstraints.tightFor(width: size.width);
    final header = this.layoutChild(
      _ChatPart.header,
      width.copyWith(maxHeight: size.height),
    );
    final belowHeader = size.height - header.height;
    final warns = syncOf(this.session.value)?.state is RefusedSyncState;
    final warning = warns ? min(this.leastWarning, belowHeader) : 0.0;
    final controls = this.layoutChild(
      _ChatPart.controls,
      width.copyWith(maxHeight: min(size.height * 0.75, belowHeader - warning)),
    );
    // The warning takes up to half of the room above the controls, or up to
    // three quarters where that shows its button. Past that, it scrolls.
    final aboveControls = belowHeader - controls.height;
    final showsButton = this.warningWithButton <= aboveControls * 0.75;
    final banner = this.layoutChild(
      _ChatPart.banner,
      width.copyWith(
        maxHeight: max(
          aboveControls / 2,
          showsButton ? this.warningWithButton : warning,
        ),
      ),
    );
    this.onControls?.call(controls.height);
    this.layoutChild(
      _ChatPart.body,
      width.tighten(height: aboveControls - banner.height),
    );
    this.positionChild(_ChatPart.header, Offset.zero);
    this.positionChild(_ChatPart.banner, Offset(0, header.height));
    this.positionChild(
      _ChatPart.body,
      Offset(0, header.height + banner.height),
    );
    this.positionChild(
      _ChatPart.controls,
      Offset(0, size.height - controls.height),
    );
  }

  @override
  bool shouldRelayout(_ChatPaneLayout oldDelegate) =>
      oldDelegate.session != this.session ||
      oldDelegate.leastWarning != this.leastWarning ||
      oldDelegate.warningWithButton != this.warningWithButton ||
      oldDelegate.onControls != this.onControls;
}

/// The line that says Cloud's server failed a check, at the head of a chat on
/// it.
class _HostFailedHead extends StatelessWidget {
  const _HostFailedHead({required this.store, required this.home});

  final ClientStore store;

  /// The chat's home's id.
  final String home;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([this.store.settings, this.store.homes]),
    builder: (context, _) {
      final store = this.store;
      if (!hostFailed(store.settings.value, store.home(this.home))) {
        return const SizedBox.shrink();
      }
      return Padding(
        padding: const EdgeInsets.only(bottom: Space.s300),
        child: Center(
          child: HostFailedLine(onTap: () => openVerification(context, store)),
        ),
      );
    },
  );
}

/// Over the chat while files are dragged over it.
class _DropNote extends StatelessWidget {
  const _DropNote({required this.images});

  /// Whether the message takes images alone.
  final bool images;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Positioned.fill(
      child: IgnorePointer(
        child: Padding(
          padding: const EdgeInsets.all(Space.s300),
          child: CustomPaint(
            foregroundPainter: DashedOutline(
              color: p.fgTertiary,
              radius: LxRadius.r300,
            ),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: p.background.withValues(alpha: 0.88),
                borderRadius: BorderRadius.circular(LxRadius.r300),
              ),
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  Icon(LxIcons.attach, size: 28, color: p.foreground),
                  const SizedBox(height: Space.s200),
                  Text(
                    "Drop ${this.images ? "images" : "files"} to attach to "
                    "your message",
                    style: context.fonts.fontUI.copyWith(
                      color: p.foreground,
                      fontVariations: [context.fonts.weightMedium],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Whether a turn runs that Stop can stop: not one stopping already, nor
/// one that waits for the user while its home isn't online, where a stop
/// would reach no home, and Deny ends the call.
bool canStop(ChatView chat, HomeView? home) => switch (chat.run) {
  RunView.idle || RunView.stopping => false,
  RunView.waitingApproval => home?.state is OnlineHomeState,
  _ => true,
};

/// Why `chat` waits on its home for want of credit, in the core's words,
/// so that only paying starts it: the home's wake was refused for it, or
/// the home sleeps and the account can't wake it.
String? creditWait(ChatView chat, HomeView? home, CreditsView? credits) {
  if (!chat.pending && chat.run == RunView.idle) return null;
  return switch ((home?.state, credits)) {
    (
      FailedHomeState(
        error: ErrorView(kind: ErrorKind.noCredit, :final message),
      ),
      _,
    ) =>
      message,
    (AsleepHomeState(), _) => credits?.whyOutMessage,
    _ => null,
  };
}

/// While a request of `chat` waits for its home to take it and the client
/// can't reach the home: why, as [unreachableWords] says it.
String? unreachableWait(ChatView chat, HomeView? home) => switch (chat.run) {
  RunView.queued || RunView.stopping => unreachableWords(home),
  RunView.idle when chat.pending => unreachableWords(home),
  _ => null,
};

/// While `chat` waits on its cloud home, whose wake failed for a reason
/// other than credit: the failure, in the core's words. While this device
/// can't sync, the header says so, and there is none.
ErrorView? wakeFailure(ChatView chat, HomeView? home, SyncState? sync) {
  if (syncWait(chat, sync) != null) return null;
  if (!chat.pending && chat.run == RunView.idle) return null;
  return switch (home) {
    HomeView(kind: HomeKind.cloud, state: FailedHomeState(:final error))
        when error.kind != ErrorKind.noCredit =>
      error,
    _ => null,
  };
}

/// While `chat` waits on what may take a while: a note over the composer on
/// how long it takes, and what the person can do. While this device can't
/// sync, the header says so, and there is none.
String? waitNote(ChatView chat, HomeView? home, SyncState? sync) {
  if (syncWait(chat, sync) != null) return null;
  if (!chat.pending && chat.run == RunView.idle) return null;
  if (chat.run == RunView.thinking && chat.modelQuiet) {
    return "The model can stay silent for minutes. Press Stop to try again, "
        "or pick another model.";
  }
  return home == null ? null : wakeNote(home);
}

/// While `chat` waits and this device can't sync: what the header says in
/// place of [runStatus], in the web's words, and whether nothing comes of
/// the wait, which has no spinner.
({String label, bool stuck})? syncWait(ChatView chat, SyncState? sync) {
  if (!chat.pending && chat.run == RunView.idle) return null;
  return switch (sync) {
    OfflineSyncState() => (label: "Offline, retrying", stuck: false),
    RefusedSyncState() => (label: "Not sent", stuck: true),
    _ => null,
  };
}

/// What a message of `chat` waiting to be sent shows under it, in the web's
/// words, by what holds it:
/// - its halted home: nothing, as the home's notice says why;
/// - this device's `sync` refused: that it isn't sent;
/// - `home` waking: the wake;
/// - nothing running that would reach `home`: the home.
SendWait? sendWait(
  ChatView chat,
  HomeView? home,
  CreditsView? credits,
  SyncState? sync,
) {
  if (chat.run == RunView.halted) return null;
  if (sync is RefusedSyncState) return (label: "Not sent", busy: false);
  if (home == null) return onItsWay;
  if (home.state is WakingHomeState) {
    return (label: "Waiting for ${home.name} to wake", busy: true);
  }
  final held =
      creditWait(chat, home, credits) != null ||
      switch (home.state) {
        FailedHomeState() ||
        UnreachableHomeState() ||
        OfflineHomeState() ||
        UnpairedHomeState() ||
        NoComputerHomeState(next: NextComputer.withPlan) => true,
        _ => false,
      };
  if (!held) return onItsWay;
  return (label: "Waiting for ${waitedFor(home)}", busy: false);
}

/// What the agent is doing, for the header, in the web's words for it. A run
/// that waits for the user's approval says nothing there, as the approval's
/// card asks.
String? runStatus(ChatView chat, HomeView? home) {
  if (!chat.pending && chat.run == RunView.idle) return null;
  final name = home?.name ?? "its home";
  return switch ((chat.run, home?.state)) {
    (RunView.halted, _) => haltOf(home)?.title,
    // A stop waiting for the home says so in the wake's place, or the wait's.
    (RunView.stopping, WakingHomeState()) => "Stopping when $name wakes",
    (_, WakingHomeState()) || (RunView.waking, _) => "Waking $name",
    (_, FailedHomeState()) when home!.kind == HomeKind.cloud =>
      "Couldn't wake $name",
    (_, UnreachableHomeState()) => "Can't reach $name",
    (RunView.stopping, _) => "Stopping when $name wakes",
    (RunView.idle || RunView.queued, _) =>
      "Waiting for ${home == null ? name : waitedFor(home)}",
    (RunView.thinking, _) =>
      chat.modelQuiet ? "Still waiting for the model" : "Thinking",
    (RunView.tool, _) => "Working",
    (RunView.waitingApproval, _) => null,
  };
}

/// When the wait that [runStatus] tells of began, while the header shows
/// how long it has run: not while it waits for the user, or for a home
/// that can't take it.
int? waitSince(ChatView chat, HomeView? home) =>
    switch ((chat.run, home?.state)) {
      (RunView.waitingApproval || RunView.halted, _) => null,
      (
        RunView.queued || RunView.stopping || RunView.idle,
        OfflineHomeState() || UnpairedHomeState() || FailedHomeState(),
      ) =>
        null,
      _ => chat.waitingSince,
    };

/// Does `fork`, which opens the new chat, once an edit of a file in the panel
/// beside the one it leaves may go.
Future<void> _fork(ClientStore store, rs.ForkIntent fork) async {
  if (await editsOf(store).mayLeave()) store.dispatch(fork);
}

/// The open chat's title, what its agent is doing, its browser, its menu,
/// and while its panel is hidden, the button that shows its tabs. An
/// incognito chat has its mask and "End incognito chat" too.
class ChatHeader extends StatelessWidget {
  const ChatHeader({
    super.key,
    required this.store,
    required this.chat,
    this.leading,
  });

  final ClientStore store;
  final ChatView? chat;
  final Widget? leading;

  /// The room from which the buttons have labels, in a wide window. A panel
  /// beside the chat can leave the header less.
  static const double labelled = 560;

  /// The room under which Desktop is in the menu, as on a small phone, where
  /// the title would else have too little. So are an incognito chat's tabs,
  /// whose place its End takes. In such a chat Browser takes Desktop's
  /// place before the title's.
  static const double tight = 390;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final browses = this.chat?.incognito != null && this.chat!.browser;
      return this.header(
        context,
        labelled:
            room.maxWidth >= ChatHeader.labelled &&
            MediaQuery.sizeOf(context).width >= LxBreakpoints.wide,
        tight: room.maxWidth < ChatHeader.tight,
        desktopFits:
            room.maxWidth >=
            ChatHeader.tight + (browses ? _TitleButton.reach : 0),
      );
    },
  );

  Widget header(
    BuildContext context, {
    required bool labelled,
    required bool tight,
    required bool desktopFits,
  }) {
    final store = this.store;
    final p = LxPalette.of(context);
    final chat = this.chat;
    return ListenableBuilder(
      listenable: Listenable.merge([store.session, store.homes, store.credits]),
      builder: (context, _) {
        final home = chat == null ? null : store.home(chat.home);
        final sync = syncOf(store.session.value)?.state;
        final unsynced = chat == null ? null : syncWait(chat, sync);
        // A chat that waits for credit, on a home whose wake failed, or on
        // a home the client can't reach, says so above the composer instead.
        final status =
            unsynced?.label ??
            (chat == null ||
                    creditWait(chat, home, store.readCredit) != null ||
                    wakeFailure(chat, home, sync) != null ||
                    unreachableWait(chat, home) != null
                ? null
                : runStatus(chat, home));
        final since = chat == null || unsynced != null
            ? null
            : waitSince(chat, home);
        // A run that waits for its halted home to start over has no
        // spinner, nor has a request this device can't send.
        final waits = unsynced?.stuck ?? chat?.run == RunView.halted;
        final incognito = chat?.incognito != null;
        final desktop = chat != null && home?.kind == HomeKind.cloud
            ? () => openDesktopView(context, store, home: chat.home)
            : null;
        return Container(
          constraints: const BoxConstraints(minHeight: 56),
          padding: EdgeInsets.only(
            left: this.leading == null ? Space.s500 : Space.s100,
            right: isDesktop ? Space.s200 : Space.s100,
          ),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: p.border)),
          ),
          child: Row(
            children: [
              ?this.leading,
              Expanded(
                // Keep the lock's full tap target inside the column.
                child: ConstrainedBox(
                  constraints: const BoxConstraints(
                    minHeight: _TitleButton.reach,
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      // On a phone the lock takes taps past the line's edges.
                      _Overhang(
                        min: Size(0, isDesktop ? 0 : _TitleButton.reach),
                        below: isDesktop ? 0 : _TitleButton.below,
                        child: Row(
                          children: [
                            Flexible(child: _Title(chat?.title ?? "New chat")),
                            if (chat?.level case final level?) ...[
                              _TitleButton(
                                icon: Icon(levelIcon(level)),
                                tooltip:
                                    "Who can read this chat: "
                                    "${readers(level)}",
                                onPressed: () => showWhoCanRead(
                                  context,
                                  store,
                                  chat!,
                                  level,
                                ),
                              ),
                              // The mask's taps, or the pencil, which takes
                              // taps first, start past the lock's.
                              if (!isDesktop)
                                SizedBox(
                                  width:
                                      _TitleButton.overhang *
                                      (incognito ? 2 : 1),
                                ),
                            ],
                            if (incognito) ...[
                              _TitleButton(
                                icon: const IncognitoMask(),
                                tooltip: incognitoChat,
                                onPressed: () => explainIncognito(context),
                              ),
                              // Its taps end before the next button's.
                              if (!isDesktop)
                                const SizedBox(width: _TitleButton.overhang),
                            ] else if (chat != null)
                              _RenameButton(
                                onPressed: () => renameChat(
                                  context,
                                  store.dispatch,
                                  chat.id,
                                  chat.title,
                                ),
                              ),
                          ],
                        ),
                      ),
                      if (status != null)
                        IgnorePointer(
                          child: Padding(
                            padding: const EdgeInsets.only(top: 3),
                            child: Row(
                              children: [
                                if (!waits)
                                  const Padding(
                                    padding: EdgeInsets.only(right: 6),
                                    child: Spinner(size: 10),
                                  ),
                                Flexible(
                                  child: Waited(
                                    label: status,
                                    since: since,
                                    builder: (text) => Text(
                                      text,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: context.fonts.fontUI.copyWith(
                                        color: waits
                                            ? p.warning
                                            : p.fgSecondary,
                                        fontSize: Fonts.size100,
                                      ),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              if (chat != null && chat.browser)
                _BrowserButton(
                  labelled: labelled,
                  onPressed: () => openLiveView(
                    context,
                    store,
                    chat: chat.id,
                    home: chat.home,
                    control: false,
                  ),
                ),
              if (desktop != null && desktopFits)
                _DesktopButton(labelled: labelled, onPressed: desktop),
              if (chat != null && incognito) ...[
                _HeaderButton(
                  icon: LxIcons.close,
                  label: endIncognitoChat,
                  labelled: labelled,
                  onPressed: () =>
                      unawaited(endIncognito(context, store, chat.id)),
                ),
                _IncognitoMenu(
                  home: home?.name,
                  onDesktop: desktopFits ? null : desktop,
                  onTabs: tight
                      ? () => showTabs(
                          context,
                          store,
                          chat: chat.id,
                          home: chat.home,
                        )
                      : null,
                  onEnd: () => unawaited(endIncognito(context, store, chat.id)),
                ),
              ] else if (chat != null)
                _ChatMenu(
                  chat: chat,
                  dispatch: store.dispatch,
                  onFork: (fork) => unawaited(_fork(store, fork)),
                  exportChat: store.exportChat,
                  sendFeedback: store.sendFeedback,
                  erases: erasesDeleted(store.session.value),
                  onDesktop: desktopFits ? null : desktop,
                  onSharedLinks:
                      home?.sharesSnapshots == true ||
                          (sharedLinks(store.session.value)?.any(
                                (share) => share.snapshotChat == chat.id,
                              ) ??
                              false)
                      ? () => unawaited(openChatLinks(context, store, chat.id))
                      : null,
                ),
              if (chat != null && !(incognito && tight))
                TabsButton(store: store, chat: chat.id, home: chat.home),
            ],
          ),
        );
      },
    );
  }
}

/// A chat's title, on two lines at most. Its type shrinks as far as the
/// standard size to keep each word on a line. With a word too long even then,
/// it is cut short on one line.
class _Title extends StatelessWidget {
  const _Title(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    final style = context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).foreground,
      fontSize: Fonts.size300,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final usual = min(
      1.5,
      MediaQuery.textScalerOf(context).scale(Fonts.size300) / Fonts.size300,
    );
    final least = min(1.0, usual);

    return LayoutBuilder(
      builder: (context, room) {
        final width = room.maxWidth;
        double longestWord(double scale) => textWidths(
          context,
          this.title,
          style: style,
          textScaler: TextScaler.linear(scale),
        ).word;

        // The font's letters are wider for their size in smaller type, so one
        // step can fall short.
        var scale = usual;
        var word = longestWord(scale);
        while (word > width && scale > least) {
          scale = max(least, scale * (width - 1) / word);
          word = longestWord(scale);
        }
        final whole = word <= width;
        return Text(
          this.title,
          maxLines: whole ? 2 : 1,
          softWrap: whole,
          textScaler: TextScaler.linear(scale),
          overflow: TextOverflow.ellipsis,
          style: style,
        );
      },
    );
  }
}

/// An icon beside the title that explains the chat: its lock or its mask. On
/// a phone its [reach]-point tap target extends past the title line via
/// [_Overhang].
class _TitleButton extends StatelessWidget {
  const _TitleButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  final Widget icon;
  final String tooltip;
  final VoidCallback onPressed;

  /// The least size of a tap target on a phone.
  static const double reach = 44;

  /// How far its taps run past each side of its box on a phone:
  /// compact density draws the box 24 px wide, 8 px under its constraints.
  static const double overhang = (reach - 24) / 2;

  /// How far its taps run past each side of a title of one line, 20 px tall.
  static const double below = (reach - 20) / 2;

  @override
  Widget build(BuildContext context) {
    final button = IconButton(
      tooltip: this.tooltip,
      onPressed: this.onPressed,
      visualDensity: VisualDensity.compact,
      padding: EdgeInsets.zero,
      constraints: const BoxConstraints.tightFor(width: 32, height: 28),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      iconSize: Fonts.size300,
      color: LxPalette.of(context).foreground,
      icon: this.icon,
    );
    return isDesktop
        ? button
        : _Overhang(min: const Size.square(reach), child: button);
  }
}

/// Takes the size its child takes at the incoming constraints, but lays the
/// child out at least `min` and centres it there, where the child draws and
/// takes taps, past this box's edges too. It takes them `below` its child
/// as well, in place of those that the box above cuts off.
class _Overhang extends SingleChildRenderObjectWidget {
  const _Overhang({
    required this.min,
    this.below = 0,
    required Widget super.child,
  });

  final Size min;
  final double below;

  @override
  _RenderOverhang createRenderObject(BuildContext context) =>
      _RenderOverhang(this.min, this.below);

  @override
  void updateRenderObject(BuildContext context, _RenderOverhang overhang) =>
      overhang
        ..min = this.min
        ..below = this.below;
}

class _RenderOverhang extends RenderShiftedBox {
  _RenderOverhang(this._min, this.below) : super(null);

  double below;

  Size _min;
  set min(Size min) {
    if (min == this._min) return;
    this._min = min;
    this.markNeedsLayout();
  }

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) =>
      constraints.constrain(this.child!.getDryLayout(constraints));

  @override
  void performLayout() {
    final child = this.child!;
    final constraints = this.constraints;
    child.layout(constraints, parentUsesSize: true);
    final size = this.size = constraints.constrain(child.size);
    final width = max(child.size.width, this._min.width);
    final height = max(child.size.height, this._min.height);
    if (width > child.size.width || height > child.size.height) {
      child.layout(
        BoxConstraints(
          minWidth: width,
          maxWidth: max(constraints.maxWidth, width),
          minHeight: height,
          maxHeight: max(constraints.maxHeight, height),
        ),
        parentUsesSize: true,
      );
    }
    (child.parentData! as BoxParentData).offset = Offset(
      (size.width - child.size.width) / 2,
      (size.height - child.size.height) / 2,
    );
  }

  // A box takes taps within its own size; this one takes them wherever its
  // child does.
  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      this.hitTestChildren(result, position: position) ||
      this.hitTestChildren(result, position: position - Offset(0, this.below));
}

/// The pencil beside a chat's title, which renames it. Short enough to keep
/// the title's line as tall as the title, above the run's status.
class _RenameButton extends StatelessWidget {
  const _RenameButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: "Rename chat",
    onPressed: this.onPressed,
    style: isDesktop
        ? IconButton.styleFrom(
            visualDensity: VisualDensity.compact,
            padding: EdgeInsets.zero,
            minimumSize: const Size(32, 28),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          )
        : phoneIconTarget.copyWith(
            padding: const WidgetStatePropertyAll(EdgeInsets.zero),
          ),
    iconSize: 16,
    color: LxPalette.of(context).fgSecondary,
    icon: const Icon(LxIcons.edit),
  );
}

/// "Browser", which opens the live view of the chat's tab, watching.
class _BrowserButton extends StatelessWidget {
  const _BrowserButton({required this.labelled, required this.onPressed});

  final bool labelled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    button: true,
    label: "See the agent's browser",
    onTap: this.onPressed,
    excludeSemantics: true,
    child: _HeaderButton(
      icon: LxIcons.visibility,
      label: "Browser",
      labelled: this.labelled,
      onPressed: this.onPressed,
    ),
  );
}

/// "Desktop", which opens the view of the chat's cloud home's desktop.
class _DesktopButton extends StatelessWidget {
  const _DesktopButton({required this.labelled, required this.onPressed});

  final bool labelled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => _HeaderButton(
    icon: LxIcons.monitor,
    label: "Desktop",
    labelled: this.labelled,
    onPressed: this.onPressed,
  );
}

/// A header button: `icon` and `label` if `labelled`. A narrow header needs
/// the room for the chat's title, so it shows `icon` alone, with `label` as
/// the tooltip and the screen reader's name.
class _HeaderButton extends StatelessWidget {
  const _HeaderButton({
    required this.icon,
    required this.label,
    required this.labelled,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  final bool labelled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    if (!this.labelled) {
      return IconButton(
        tooltip: this.label,
        style: isDesktop ? null : phoneIconTarget,
        onPressed: this.onPressed,
        icon: Icon(this.icon),
      );
    }
    return TextButton.icon(
      onPressed: this.onPressed,
      icon: Icon(this.icon, size: 18),
      label: Text(this.label),
    );
  }
}

class _ChatMenu extends StatelessWidget {
  const _ChatMenu({
    required this.chat,
    required this.dispatch,
    required this.onFork,
    required this.exportChat,
    required this.sendFeedback,
    required this.erases,
    this.onDesktop,
    this.onSharedLinks,
  });

  final ChatView chat;
  final ValueChanged<rs.Intent> dispatch;

  /// Forks the chat, which opens the new one.
  final ValueChanged<rs.ForkIntent> onFork;

  /// Saves a chat as a Markdown file that holds `parts`.
  final Future<void> Function(String chat, ExportParts parts) exportChat;

  /// Null where the client can't send feedback.
  final SendFeedback? sendFeedback;

  /// Deleting it erases it, as its dialog then says.
  final bool erases;

  /// Opens the home's desktop, where the header has no button for it.
  final VoidCallback? onDesktop;

  /// Opens this chat's shared links, when the menu offers them.
  final VoidCallback? onSharedLinks;

  @override
  Widget build(BuildContext context) => PopupMenuButton<String>(
    tooltip: "Chat actions",
    style: isDesktop ? null : phoneIconTarget,
    icon: const Icon(LxIcons.more),
    position: PopupMenuPosition.under,
    onSelected: (choice) {
      final ChatView(:id, :title, :held) = this.chat;
      switch (choice) {
        case "desktop":
          this.onDesktop?.call();
        case "new":
          this.onFork(rs.ForkIntent(chat: id));
        case "export":
          chooseExport(context, this.exportChat, id);
        case "links":
          this.onSharedLinks?.call();
        case "feedback":
          shareFeedback(
            context,
            this.sendFeedback!,
            chat: (id: id, title: title, held: held),
          );
        case "delete":
          deleteChat(context, this.dispatch, id, title, erases: this.erases);
      }
    },
    itemBuilder: (context) => [
      if (this.onDesktop != null)
        const PopupMenuItem(value: "desktop", child: Text("Desktop")),
      // A fork of none of the chat's history.
      const PopupMenuItem(value: "new", child: Text("New chat on this home")),
      // Export reads the log, which holds a new chat once its home writes it.
      if (this.chat.held)
        const PopupMenuItem(value: "export", child: Text("Export")),
      if (this.onSharedLinks != null)
        const PopupMenuItem(value: "links", child: Text("Shared links")),
      if (this.sendFeedback != null)
        PopupMenuItem(value: "feedback", child: Text(feedback.action)),
      const PopupMenuItem(value: "delete", child: Text("Delete")),
    ],
  );
}

/// An incognito chat's menu: the home it runs on, and its end.
class _IncognitoMenu extends StatelessWidget {
  const _IncognitoMenu({
    required this.home,
    required this.onDesktop,
    required this.onTabs,
    required this.onEnd,
  });

  final String? home;

  /// Opens the home's desktop, where the header has no button for it.
  final VoidCallback? onDesktop;

  /// Shows the chat's tabs, where the header has no button for them.
  final VoidCallback? onTabs;
  final VoidCallback onEnd;

  @override
  Widget build(BuildContext context) => PopupMenuButton<VoidCallback>(
    tooltip: "Chat actions",
    style: isDesktop ? null : phoneIconTarget,
    icon: const Icon(LxIcons.more),
    position: PopupMenuPosition.under,
    onSelected: (choice) => choice(),
    itemBuilder: (context) => [
      if (this.home case final home?)
        PopupMenuItem(enabled: false, child: Text("On $home")),
      if (this.onDesktop case final onDesktop?)
        PopupMenuItem(value: onDesktop, child: const Text("Desktop")),
      if (this.onTabs case final onTabs?)
        PopupMenuItem(value: onTabs, child: const Text("Show tabs")),
      PopupMenuItem(value: this.onEnd, child: const Text(endIncognitoChat)),
    ],
  );
}

/// A new chat's welcome or credit limit, with a choice of home.
class NewChatWelcome extends StatefulWidget {
  const NewChatWelcome({super.key, required this.store});

  final ClientStore store;

  @override
  State<NewChatWelcome> createState() => _NewChatWelcomeState();
}

/// Announces the welcome when credit no longer bars a new chat.
class _NewChatWelcomeState extends State<NewChatWelcome> {
  static const heading = "What should we do?";

  /// Whether the last credit update left the welcome behind a limit.
  late bool blocked;

  /// Announce the welcome when the account can chat again.
  bool unblocked = false;

  /// A halted home's notice takes precedence over a credit limit.
  static rs.CreditsSummary? welcomeLimit(
    CreditsView? credits,
    HomeView? home,
  ) => home?.state is HaltedHomeState ? null : blockedCredits(credits, home);

  @override
  void initState() {
    super.initState();
    final store = this.widget.store;
    this.blocked = welcomeLimit(store.readCredit, store.selectedHome) != null;
    store.credits.addListener(this.onCredits);
  }

  @override
  void dispose() {
    this.widget.store.credits.removeListener(this.onCredits);
    super.dispose();
  }

  void onCredits() {
    final store = this.widget.store;
    final blocked = welcomeLimit(store.readCredit, store.selectedHome) != null;
    if (this.blocked && !blocked) {
      this.setState(() => this.unblocked = true);
      final opening = openingOf(store.selectedHome);
      announce(this.context, opening?.greeting ?? heading);
    }
    this.blocked = blocked;
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.session,
        store.homes,
        store.chats,
        store.credits,
        store.settings,
        store.models,
        store.newChatModel,
      ]),
      builder: (context, _) {
        final homes = store.homes.value;
        final credits = store.readCredit;
        final home = store.selectedHome;
        final blocked = welcomeLimit(credits, home);
        // Quiet until the credit is read, and while the sync can't yet say
        // whether the account has had a chat; a credit limit comes first.
        final waits =
            inFirstSync(store.session.value) ||
            home?.newChat is WaitingNewChatView;
        if (credits == null || (blocked == null && waits)) {
          return _Unread(
            offline: switch (syncOf(store.session.value)?.state) {
              OfflineSyncState(:final error) => error.message,
              _ => null,
            },
          );
        }
        final opening = blocked != null ? null : openingOf(home);
        // Where the platform takes no announcements, the heading that comes
        // once credits return reads itself out.
        final announced =
            this.unblocked && !MediaQuery.supportsAnnounceOf(context);
        var content = const <Widget>[];
        if (blocked == null) {
          final summary = credits.summary;
          final spent = cloudComputerSpent(home, summary);
          final lead =
              (home == null ? null : computerDeleted(home)) ??
              (opening == null && !spent ? newChatLead(home) : null);
          // The opening reads as the agent's message, from the left.
          final align = opening == null ? TextAlign.center : TextAlign.start;
          final secondary = context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            height: 1.4,
          );
          final free = freeTimeLine(credits, store.chats.value.length);
          final starts = switch (home?.newChat) {
            OpeningNewChatView(:final tasks) => tasks,
            PlainNewChatView(:final suggestions) => suggestions,
            WaitingNewChatView() || null => const <String>[],
          };
          final connect = opening?.connect;
          final drawn = drawnOpening(home);
          final held = store.sendHold(null) != null;
          content = [
            if (opening != null)
              _FoldsByLine(
                child: OpeningMessage(opening: opening, announced: announced),
              ),
            if (lead != null || spent) const SizedBox(height: Space.s200),
            if (lead != null)
              Text(lead, textAlign: align, style: secondary)
            else if (spent)
              CloudComputerNotice(
                store: store,
                showPlan: summary?.action == rs.CreditsAction.seePlan,
                welcomeAlign: align,
              ),
            if (free != null) ...[
              const SizedBox(height: Space.s200),
              Text(
                free,
                textAlign: align,
                style: context.fonts.fontUI.copyWith(
                  color: p.foreground,
                  height: 1.4,
                ),
              ),
            ],
            // A halted home refuses every send.
            if (home?.state is! HaltedHomeState) ...[
              const SizedBox(height: Space.s500),
              for (final (i, text) in starts.indexed) ...[
                if (i > 0) const SizedBox(height: Space.s200),
                OutlinedButton(
                  onPressed: held
                      ? null
                      : () => sendMessage(
                          store,
                          chat: null,
                          opening: drawn,
                          text: text,
                        ),
                  style: opening == null
                      ? null
                      : OutlinedButton.styleFrom(
                          alignment: Alignment.centerLeft,
                        ),
                  child: Text(
                    text,
                    textAlign: align,
                    style: TextStyle(
                      height: secondary.height,
                      // A step lighter on a Mac, where medium looks heavy here.
                      fontVariations: Fonts.thickened
                          ? [context.fonts.weightNormal]
                          : null,
                    ),
                    textHeightBehavior: const TextHeightBehavior(
                      applyHeightToFirstAscent: false,
                      applyHeightToLastDescent: false,
                    ),
                  ),
                ),
              ],
              if (!held &&
                  home != null &&
                  connect != null &&
                  drawn != null) ...[
                const SizedBox(height: Space.s300),
                ConnectLine(
                  key: ValueKey((drawn, store.connectionKey(home.id))),
                  home: home,
                  settings: store.settings.value,
                  line: connect,
                  opening: drawn,
                  picks: () => store.newChatPicks,
                  store: store,
                ),
              ] else if (home != null &&
                  drawn != null &&
                  !startsAgain(home.connect.flow)) ...[
                // The grant can arrive before the flow ends.
                const SizedBox(height: Space.s300),
                ConnectFlowStatus(
                  current: () => drawnOpening(store.selectedHome) == drawn,
                  home: home.id,
                  flow: home.connect.flow!,
                  store: store,
                ),
              ],
            ],
            if (home != null) ...[
              const SizedBox(height: Space.s500),
              Align(
                alignment: opening == null
                    ? Alignment.center
                    : Alignment.centerLeft,
                child: _HomeChooser(
                  home: home,
                  homes: homes,
                  credits: credits,
                  onSelect: (home) =>
                      store.dispatch(rs.SelectHomeIntent(home: home)),
                ),
              ),
              if (hostFailed(store.settings.value, home)) ...[
                const SizedBox(height: Space.s200),
                HostFailedLine(onTap: () => openVerification(context, store)),
              ],
            ],
          ];
        }
        return LayoutBuilder(
          builder: (context, room) {
            final large = _compacts(context, room.maxWidth, chat: null);
            if (opening != null) {
              return _WelcomeScroll(
                padding: const EdgeInsets.all(Space.s600),
                // The opening supplies its own ghost or tagged logo.
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 520),
                  child: _WelcomeColumn(
                    fold: large ? room.maxHeight - Space.s600 : double.infinity,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: content,
                  ),
                ),
              );
            }

            const gap = Space.s400;
            final headingStyle = context.fonts.fontHeadline.copyWith(
              color: p.foreground,
              fontSize: Fonts.size600,
            );
            final compact = blocked == null && large;
            final fitted = compact
                ? fitHeading(
                    context,
                    headingStyle,
                    Size(
                      room.maxWidth - 2 * Space.s600,
                      room.maxHeight - 2 * Space.s100,
                    ),
                  )
                : null;
            // A tall heading takes room from the padding.
            final padding = EdgeInsets.symmetric(
              horizontal: Space.s600,
              vertical: fitted == null
                  ? Space.s600
                  : min(Space.s600, (room.maxHeight - fitted.height) / 2),
            );
            final height = room.maxHeight - padding.vertical;
            final logoHeight = large && blocked != null
                ? Fonts.size800
                : fitted == null
                ? height
                : height - gap - fitted.height;
            return _WelcomeScroll(
              padding: padding,
              child: _WelcomeColumn(
                fold: compact ? room.maxHeight - padding.top : double.infinity,
                children: [
                  if (logoHeight >= Fonts.size800) ...[
                    ConstrainedBox(
                      constraints: BoxConstraints(maxHeight: logoHeight),
                      child: const FittedBox(
                        fit: BoxFit.scaleDown,
                        child: LxLogo(size: Fonts.size800),
                      ),
                    ),
                    const SizedBox(height: gap),
                  ],
                  if (blocked == null && (!compact || fitted != null))
                    Semantics(
                      header: true,
                      liveRegion: announced,
                      child: Text(
                        heading,
                        textAlign: TextAlign.center,
                        style: fitted?.style ?? headingStyle,
                      ),
                    ),
                  ...content,
                  if (blocked != null)
                    this.limit(
                      context,
                      blocked,
                      home: home,
                      credits: credits,
                      height: large
                          ? height -
                                MediaQuery.paddingOf(context).bottom -
                                logoHeight -
                                gap
                          : null,
                    ),
                ],
              ),
            );
          },
        );
      },
    );
  }

  /// The credit limit, `height` tall at most if given, and what goes with it.
  Widget limit(
    BuildContext context,
    rs.CreditsSummary blocked, {
    required HomeView? home,
    required CreditsView credits,
    required double? height,
  }) {
    final store = this.widget.store;
    final deleted = home == null || blocked.plan is rs.BrokenCreditsPlan
        ? null
        : computerDeleted(home);
    final notes = [
      if (deleted != null) Text(deleted, textAlign: TextAlign.center),
      if (home != null && hostFailed(store.settings.value, home))
        HostFailedLine(onTap: () => openVerification(context, store)),
    ];
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 440),
      child: Column(
        spacing: Space.s200,
        children: [
          // In large text the notes would push the card's button off screen.
          if (height == null) ...notes,
          CreditLimit(summary: blocked, store: store, height: height),
          if (height != null) ...notes,
          if (home != null)
            _HomeChooser(
              home: home,
              homes: store.homes.value,
              credits: credits,
              onSelect: (home) =>
                  store.dispatch(rs.SelectHomeIntent(home: home)),
            ),
        ],
      ),
    );
  }

  /// The heading in the largest type that shows it whole in `room`, no smaller
  /// than the text below it. None if even that is too large.
  static ({TextStyle style, double height})? fitHeading(
    BuildContext context,
    TextStyle style,
    Size room,
  ) {
    for (var size = style.fontSize!; size >= Fonts.size300; size--) {
      final fitted = style.copyWith(fontSize: size);
      final height = textHeight(
        context,
        heading,
        style: fitted,
        maxWidth: room.width,
      );
      if (height <= room.height) return (style: fitted, height: height);
    }
    return null;
  }
}

/// Centers a new chat's welcome, and scrolls what the screen can't hold. A
/// scrollbar then shows at rest, since the part on screen may read as complete.
class _WelcomeScroll extends StatefulWidget {
  const _WelcomeScroll({required this.padding, required this.child});

  final EdgeInsets padding;
  final Widget child;

  @override
  State<_WelcomeScroll> createState() => _WelcomeScrollState();
}

class _WelcomeScrollState extends State<_WelcomeScroll> {
  final ScrollController controller = ScrollController();

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ScrollConfiguration(
    // Desktops would add a second scrollbar.
    behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
    child: Scrollbar(
      controller: this.controller,
      thumbVisibility: true,
      child: Center(
        child: SingleChildScrollView(
          controller: this.controller,
          padding: this.widget.padding,
          child: this.widget.child,
        ),
      ),
    ),
  );
}

/// A column whose child across the `fold`, where the screen ends before any
/// scrolling, starts below it instead of being cut. Of a [_FoldsByLine] child,
/// only the line across the fold does.
class _WelcomeColumn extends Column {
  const _WelcomeColumn({
    required this.fold,
    super.crossAxisAlignment,
    super.children,
  }) : super(mainAxisSize: MainAxisSize.min);

  /// Down from the column's top; infinite to leave every child in place.
  final double fold;

  @override
  _RenderWelcomeColumn createRenderObject(BuildContext context) =>
      _RenderWelcomeColumn(
        fold: this.fold,
        crossAxisAlignment: this.crossAxisAlignment,
        textDirection: this.getEffectiveTextDirection(context),
      );

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderWelcomeColumn renderObject,
  ) {
    super.updateRenderObject(context, renderObject);
    renderObject.fold = this.fold;
  }
}

class _RenderWelcomeColumn extends RenderFlex {
  _RenderWelcomeColumn({
    required this._fold,
    super.crossAxisAlignment,
    super.textDirection,
  }) : super(direction: Axis.vertical, mainAxisSize: MainAxisSize.min);

  double _fold;

  set fold(double value) {
    if (this._fold == value) return;
    this._fold = value;
    this.markNeedsLayout();
  }

  @override
  void performLayout() {
    super.performLayout();
    var shift = 0.0;
    for (
      var child = this.firstChild;
      child != null;
      child = this.childAfter(child)
    ) {
      final data = child.parentData! as FlexParentData;
      final top = data.offset.dy;
      if (shift == 0 &&
          top < this._fold &&
          top + child.size.height > this._fold) {
        final fold = this._fold - top;
        shift = child is _RenderFoldsByLine ? child.underLine(fold) : fold;
      }
      data.offset = data.offset.translate(0, shift);
    }
    this.size = this.constraints.constrain(
      Size(this.size.width, this.size.height + shift),
    );
  }
}

/// Text that a [_WelcomeColumn] may part at its fold, between two lines.
class _FoldsByLine extends SingleChildRenderObjectWidget {
  const _FoldsByLine({required super.child});

  @override
  _RenderFoldsByLine createRenderObject(BuildContext context) =>
      _RenderFoldsByLine();
}

class _RenderFoldsByLine extends RenderProxyBox {
  /// How much of the line across `fold` is above it: how far down to move the
  /// text for that line to start there.
  double underLine(double fold) {
    var under = 0.0;
    void visit(RenderObject part) {
      if (part is! RenderParagraph) return part.visitChildren(visit);
      final top = MatrixUtils.transformPoint(
        part.getTransformTo(this),
        Offset.zero,
      ).dy;
      final lines = part.getBoxesForSelection(
        TextSelection(
          baseOffset: 0,
          extentOffset: part.text.toPlainText().length,
        ),
        boxHeightStyle: BoxHeightStyle.max,
      );
      for (final line in lines) {
        if (top + line.top < fold && top + line.bottom > fold) {
          under = max(under, fold - top - line.top);
        }
      }
    }

    this.visitChildren(visit);
    return under;
  }
}

/// What a new chat shows until the credit is read, or while a first sync
/// can't yet say whether the account has had a chat: nothing, or the core's
/// words for why the sync is `offline` while it is.
class _Unread extends StatelessWidget {
  const _Unread({required this.offline});

  final String? offline;

  @override
  Widget build(BuildContext context) {
    final offline = this.offline;
    if (offline == null) {
      return Semantics(label: "Loading", child: const SizedBox.expand());
    }
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(Space.s600),
        child: Text(
          offline,
          textAlign: TextAlign.center,
          style: context.fonts.fontUI.copyWith(
            color: LxPalette.of(context).fgSecondary,
            height: 1.4,
          ),
        ),
      ),
    );
  }
}

/// "Runs on Cloud ▾": which home a new chat goes to.
class _HomeChooser extends StatelessWidget {
  const _HomeChooser({
    required this.home,
    required this.homes,
    required this.credits,
    required this.onSelect,
  });

  final HomeView home;
  final List<HomeView> homes;
  final CreditsView credits;

  /// Sends new chats to the home with this id.
  final ValueChanged<String> onSelect;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return PopupMenuButton<String>(
      tooltip: "Where new chats run",
      position: PopupMenuPosition.under,
      onSelected: this.onSelect,
      itemBuilder: (context) => [
        for (final home in this.homes)
          CheckedPopupMenuItem(
            value: home.id,
            checked: home.selected,
            child: Text("${home.name} · ${homeStatus(home, this.credits)}"),
          ),
      ],
      child: Container(
        constraints: BoxConstraints(minHeight: isDesktop ? 0 : 44),
        padding: const EdgeInsets.symmetric(
          horizontal: Space.s400,
          vertical: Space.s200,
        ),
        decoration: BoxDecoration(
          color: p.surface,
          borderRadius: BorderRadius.circular(LxRadius.r400),
          border: Border.all(color: p.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              this.home.kind == HomeKind.cloud ? LxIcons.cloud : LxIcons.laptop,
              size: 18,
              color: p.fgSecondary,
            ),
            const SizedBox(width: Space.s200),
            Flexible(
              child: Text(
                "Runs on ${this.home.name}",
                style: context.fonts.fontUI.copyWith(fontSize: Fonts.size200),
              ),
            ),
            HomeDot(state: this.home.state),
            const SizedBox(width: Space.s100),
            Icon(LxIcons.chevronDown, size: 18, color: p.fgSecondary),
          ],
        ),
      ),
    );
  }
}
