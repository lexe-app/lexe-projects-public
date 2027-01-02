// The open chat's blocks: one widget per kind of block.

import 'dart:async' show unawaited;
import 'dart:convert' show JsonEncoder, jsonDecode;
import 'dart:math' show max, min;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweredApprovalState,
        AnsweredQuestionState,
        AnsweringApprovalState,
        AnsweringFolderRequestState,
        ApprovalBlockContent,
        AskedApprovalState,
        AskedFolderRequestState,
        AssistantBlockContent,
        AttachmentView,
        Block,
        BlockContent,
        Branches,
        ConnectableProvider,
        ConnectedOfferState,
        ConnectorOfferBlockContent,
        CostView,
        CutTurnOutcome,
        DeclinedOfferState,
        EffectBlockContent,
        FailedTurnOutcome,
        FieldPreviewRow,
        FileOutputPart,
        FolderRequestBlockContent,
        Grant,
        HandOverBlockContent,
        HomeView,
        ModelView,
        MovedOnOfferState,
        NoAnswerTurnOutcome,
        NoCreditTurnOutcome,
        NotNowFolderRequestState,
        NotSharedFolderRequestState,
        OfferBlockContent,
        OrderBlockContent,
        PendingSendBlockContent,
        PicturesBlockContent,
        PlacesBlockContent,
        PreviewSubject,
        PreviewView,
        ProductsBlockContent,
        QuestionBlockContent,
        QuestionState,
        ReasoningBlockContent,
        RoutineRef,
        SharedFolderRequestState,
        StepsTurnOutcome,
        StoppedTurnOutcome,
        SummaryBlockContent,
        TextOutputPart,
        TextPreviewRow,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        TurnEndBlockContent,
        TurnOutcome,
        UnavailableConnectableView,
        UserBlockContent,
        WaitingOfferState,
        WaitingQuestionState;
import 'package:flutter/foundation.dart'
    show Listenable, ValueListenable, listEquals;
import 'package:flutter/gestures.dart'
    show PointerDeviceKind, PointerUpEvent, kLongPressTimeout, kTouchSlop;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show BoxHitTestResult, RenderProxyBox;
import 'package:flutter/services.dart';
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/about.dart' show aboutTool;
import 'package:lexe_bot/connections.dart'
    show
        ConnectStep,
        ProviderStep,
        connectTitle,
        continueWith,
        offerLine,
        offerTitle,
        providersOf,
        saysEnded,
        startsAgain;
import 'package:lexe_bot/connectors.dart' show offerStep, serviceDoes;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/files.dart'
    show isHighSurrogate, textPieces, writtenFile;
import 'package:lexe_bot/memory.dart' show memoryTools;
import 'package:lexe_bot/report.dart' show report;
import 'package:lexe_bot/send_key.dart' show SendKey, sendsMessage;
import 'package:lexe_bot/store.dart' show BlockList, ClientStore, ReportReply;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/tool_calls.dart'
    show FoundPages, ReadPage, WebResult, failureText, webResult, whyFailed;
import 'package:lexe_bot/widget/attached.dart'
    show AttachedPictures, MessagePictures, pictureTypes;
import 'package:lexe_bot/widget/cards.dart'
    show OrderCard, PlaceCards, ProductsCard;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        Description,
        ErrorLine,
        ErrorWithButton,
        FadedEdges,
        LineWrap,
        ReadableWidth,
        Spinner,
        Waited,
        WordedField,
        WrapButton,
        WrappableLines,
        copyText,
        isDesktop,
        phoneIconTarget,
        smallButton,
        smallOutlined;
import 'package:lexe_bot/widget/connections.dart'
    show ConnectFlowStatus, ConnectSteps;
import 'package:lexe_bot/widget/markdown.dart'
    show Markdown, OpenFile, PacedMarkdown, markdownText, openLink;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu, MoreMenuItem;
import 'package:lexe_bot/widget/message_cap.dart' show OverCapPaste, maxMessage;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;
import 'package:lexe_bot/widget/payment.dart' show Callout;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture, PicturesCard;
import 'package:lexe_bot/widget/shared_link.dart' show CopyLink;
import 'package:lexe_bot/widget/snapshot.dart' show shareSnapshotLabel;

const String _shareDocument = "share_document";

/// What a message waiting to be sent shows under it: what it waits for, and
/// whether something runs to send it.
typedef SendWait = ({String label, bool busy});

/// A message on its way.
const SendWait onItsWay = (label: "Sending", busy: true);

/// What a block's actions need from the chat around it.
class BlockActions {
  const BlockActions({
    required this.dispatch,
    this.onFork,
    this.connections,
    required this.send,
    required this.goOn,
    this.sendHeld,
    required this.picture,
    required this.attached,
    required this.report,
    required this.blocks,
    required this.models,
    required this.homes,
    required this.settings,
    this.shares,
    this.sharesSnapshots = false,
    required this.modelName,
    required this.chat,
    this.incognito = false,
    this.chatModel,
    required this.run,
    this.sending = onItsWay,
    required this.onEdit,
    required this.onCredits,
    required this.onMemory,
    required this.onAbout,
    required this.onFile,
    required this.onBrowser,
  });

  /// Sends the client an intent.
  final ValueChanged<rs.Intent> dispatch;

  /// Forks the chat, which opens the new one; none to just [dispatch] it.
  final ValueChanged<rs.ForkIntent>? onFork;

  /// The live flow behind an offer's controls.
  final ClientStore? connections;

  Key offerKey(String home, String call) =>
      ValueKey((this.chat, call, home, this.connections?.connectionKey(home)));

  /// Read again after a menu or confirmation closes.
  final ValueGetter<bool>? sendHeld;

  bool get held => this.sendHeld?.call() ?? false;

  /// Sends a message in the open chat, as its composer does.
  final ValueChanged<String> send;

  /// Goes on from the turn cut off that ends the open chat, with no message
  /// of the user's.
  final VoidCallback goOn;

  /// A picture's bytes, downloaded once while kept.
  final LoadPicture picture;

  /// The pictures that messages carry.
  final AttachedPictures attached;

  /// Reports a reply to Lexe.
  final ReportReply report;

  /// The open chat's blocks, which tell a block's turn, approval and the
  /// effects after it.
  final BlockList blocks;

  /// The provider's models, which name the models that replies came from.
  final ValueListenable<List<ModelView>> models;

  /// The homes, whose `connect` an offer's card shows.
  final ValueListenable<List<HomeView>> homes;

  /// The account's settings, which say what an offer of mail allows; none
  /// until they come.
  final ValueListenable<rs.SettingsView?> settings;

  /// Shared copies, once this device has read the account log.
  final List<rs.ShareView>? shares;

  /// Whether this chat's home publishes snapshots.
  final bool sharesSnapshots;

  MessageAction snapshotAction(String node) => MessageAction(
    label: shareSnapshotLabel,
    icon: LxIcons.link,
    onPressed: () =>
        this.dispatch(rs.ReviewSnapshotIntent(chat: this.chat, through: node)),
  );

  /// A model's name for the user, or the default's for none.
  final String Function(String? model) modelName;

  /// The open chat's id.
  final String chat;

  /// Whether the open chat is incognito, which no action that writes or reads
  /// the account's log takes: an edit, a rewind, a regeneration, a fork, a
  /// report, or going on from a turn.
  final bool incognito;

  /// Whether the open chat's messages and replies may be run again.
  bool get reruns => !this.incognito && !this.held;

  /// The model the open chat is set to, which a reply names only if it came
  /// from another.
  final String? chatModel;

  /// The open chat's run.
  final rs.RunView run;

  /// Whether the open chat's turn runs.
  bool get running => this.run != rs.RunView.idle;

  /// What a message waiting to be sent shows under it, if anything.
  final SendWait? sending;

  /// What shows for a message on its way that a client sent for the user to
  /// go on from a turn cut off: [sending], but nothing while the message is
  /// only being sent, as the user sent none.
  SendWait? get goingOn => this.sending == onItsWay ? null : this.sending;

  /// Starts editing the user message whose block has the key, or stops on
  /// null.
  final ValueChanged<String?> onEdit;

  /// Opens the credit page.
  final VoidCallback onCredits;

  /// Opens Settings at what the open chat's home remembers.
  final VoidCallback onMemory;

  /// Opens Settings at what the user set about themselves.
  final VoidCallback onAbout;

  /// Opens Files at the file, or the folder, at a path on the open chat's
  /// home.
  final OpenFile onFile;

  /// Opens the live view of the open chat's tab, taking its control if
  /// asked to.
  final void Function({required bool control}) onBrowser;

  /// Does `act`, which leaves the effects after block `key` behind: a rewind,
  /// an edit, a regeneration or a fork. They stay done, so the user confirms
  /// first if there are any.
  Future<void> pastEffects(
    BuildContext context,
    String key, {
    required String verb,
    required VoidCallback act,
    bool sends = true,
  }) async {
    if (sends && this.held) return;
    final effects = this.blocks.effectsAfter(key);
    if (effects.isEmpty) return act();
    final p = LxPalette.of(context);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AppAlertDialog(
        title: Text("$verb anyway?"),
        content: SizedBox(
          width: 400,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                "What the agent did after this point stays done:",
                style: context.fonts.fontUI.copyWith(
                  color: p.fgSecondary,
                  height: 1.4,
                ),
              ),
              const SizedBox(height: Space.s300),
              for (final what in effects)
                Padding(
                  padding: const EdgeInsets.only(bottom: Space.s200),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Icon(LxIcons.effect, size: 18, color: p.warning, fill: 1),
                      const SizedBox(width: Space.s200),
                      Expanded(child: Text(what, style: context.fonts.fontUI)),
                    ],
                  ),
                ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text("Cancel"),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
            child: Text(verb),
          ),
        ],
      ),
    );
    if (confirmed == true && (!sends || !this.held)) act();
  }
}

/// A block of the open chat, redrawn when its own notifier changes.
class BlockView extends StatelessWidget {
  const BlockView({
    super.key,
    required this.block,
    required this.actions,
    required this.last,
    this.editing = false,
    this.stacked = false,
    this.request,
  });

  final ValueListenable<Block> block;
  final BlockActions actions;

  /// The chat's last block, whose actions stay in view.
  final bool last;

  /// The user message is being edited.
  final bool editing;

  /// A line of a [StackView], or a row of a [StepsView], which sets it out.
  final bool stacked;

  /// For a turn's last reply, or the note of a turn cut off with none, if no
  /// steps show what its request cost: the message that starts the request,
  /// whose figure the block shows.
  final ValueListenable<Block>? request;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.block,
    builder: (context, block, _) {
      final approval = switch (block.content) {
        ToolCallBlockContent(status: ToolStatus.waiting, :final node) =>
          this.actions.blocks.approvalOf(node),
        _ => null,
      };
      if (approval == null) return this.row(block);
      // A call that waits for its approval gives way to the approval's card
      // until it is answered.
      return ValueListenableBuilder(
        valueListenable: approval,
        builder: (context, approval, _) => approvalAnswer(approval) == null
            ? const SizedBox.shrink()
            : this.row(block),
      );
    },
  );

  /// The block's row: none for an answered approval, which folds into its
  /// tool call, as the call shows the answer, nor for a message that a client
  /// sent for the user to go on from a turn cut off, unless it has versions
  /// or waits for more than being sent.
  Widget row(Block block) => switch (block.content) {
    ApprovalBlockContent(state: AnsweredApprovalState()) =>
      const SizedBox.shrink(),
    final content when this.goesOnUnseen(content) => const SizedBox.shrink(),
    _ when this.stacked => this.content(block),
    _ => _BlockRow(
      padding: _padding(block.content),
      child: this.content(block),
    ),
  };

  /// Whether `content` is a message that a client sent for the user to go on
  /// from a turn cut off, with nothing of its own to show.
  bool goesOnUnseen(BlockContent content) => switch (content) {
    UserBlockContent(continues: true, branches: null) => true,
    PendingSendBlockContent(continues: true) => this.actions.goingOn == null,
    _ => false,
  };

  /// Whether all that follows block `key` is a message that goes on from it,
  /// which doesn't show.
  bool awaitsNext(String key) {
    final blocks = this.actions.blocks;
    final later = blocks.keys.skipWhile((other) => other != key).skip(1);
    return later.isNotEmpty &&
        later.every((key) => this.goesOnUnseen(blocks[key].value.content));
  }

  // A removed block keeps its notifier until the next frame.
  ValueGetter<bool> currentOffer(Block shown) {
    final blocks = this.actions.blocks;
    final listed = blocks.contains(this.block);
    return () =>
        identical(this.block.value, shown) &&
        (!listed || blocks.contains(this.block));
  }

  Widget content(Block block) => switch (block.content) {
    // The user didn't write it: only its versions show, where a message's do.
    UserBlockContent(continues: true, :final branches?) => Align(
      alignment: Alignment.centerRight,
      child: BranchSwitcher(branches: branches, actions: this.actions),
    ),
    final UserBlockContent user => UserMessage(
      blockKey: block.key,
      user: user,
      actions: this.actions,
      editing: this.editing,
    ),
    // Its row shows only while there is a wait to say.
    PendingSendBlockContent(continues: true) => Center(
      child: _SendWaitLine(wait: this.actions.goingOn!),
    ),
    PendingSendBlockContent(:final text, :final attachments) => _PendingSend(
      text: text,
      files: attachments,
      pictures: this.actions.attached,
      wait: this.actions.sending,
    ),
    final AssistantBlockContent reply => AssistantMessage(
      blockKey: block.key,
      reply: reply,
      actions: this.actions,
      request: this.request,
    ),
    final ReasoningBlockContent reasoning => _Reasoning(
      reasoning: reasoning,
      actions: this.actions,
    ),
    final ToolCallBlockContent call => ToolCallCard(
      call: call,
      actions: this.actions,
    ),
    final ApprovalBlockContent approval => ApprovalCard(
      approval: approval,
      actions: this.actions,
    ),
    final SummaryBlockContent summary => _Summary(
      summary: summary,
      actions: this.actions,
    ),
    final EffectBlockContent effect => _Effect(
      effect: effect,
      rewinds: !this.actions.incognito,
    ),
    final OfferBlockContent offer => ValueListenableBuilder(
      valueListenable: this.actions.homes,
      builder: (context, homes, _) => ValueListenableBuilder(
        valueListenable: this.actions.settings,
        builder: (context, settings, _) => OfferCard(
          offer: offer,
          current: this.currentOffer(block),
          home: homes.where((home) => home.id == offer.home).firstOrNull,
          settings: settings,
          actions: this.actions,
        ),
      ),
    ),
    final FolderRequestBlockContent request => FolderRequestCard(
      request: request,
      actions: this.actions,
    ),
    final QuestionBlockContent question => QuestionCard(
      question: question,
      actions: this.actions,
    ),
    final HandOverBlockContent handOver => HandOverCard(
      handOver: handOver,
      actions: this.actions,
    ),
    final PicturesBlockContent pictures => PicturesCard(
      pictures: pictures,
      load: this.actions.picture,
    ),
    final ProductsBlockContent products => ProductsCard(
      products: products,
      load: this.actions.picture,
    ),
    final OrderBlockContent order => OrderCard(order: order),
    final PlacesBlockContent places => PlaceCards(
      places: places,
      load: this.actions.picture,
    ),
    final ConnectorOfferBlockContent offer => ValueListenableBuilder(
      valueListenable: this.actions.homes,
      builder: (context, homes, _) => ValueListenableBuilder(
        valueListenable: this.actions.settings,
        builder: (context, settings, _) => ConnectorOfferCard(
          offer: offer,
          current: this.currentOffer(block),
          home: homes.where((home) => home.id == offer.home).firstOrNull,
          settings: settings,
          actions: this.actions,
        ),
      ),
    ),
    TurnEndBlockContent(:final outcome, :final branches) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _TurnEnd(
          outcome: outcome,
          request: this.request,
          onCredits: this.actions.onCredits,
          onContinue: !this.last || !this.actions.reruns
              ? null
              : () {
                  if (this.actions.held) return;
                  if (outcome is CutTurnOutcome) return this.actions.goOn();
                  this.actions.send("Continue");
                },
          awaitsNext: outcome is CutTurnOutcome && this.awaitsNext(block.key),
          onTryAgain: this.last ? this.tryAgain(block.key) : null,
        ),
        // A turn that shows no reply or call has its versions here.
        if (branches != null)
          BranchSwitcher(branches: branches, actions: this.actions),
      ],
    ),
  };

  /// Runs the turn that ended at block `key` again from its message, as a
  /// new branch; null if its message isn't shown.
  ValueChanged<BuildContext>? tryAgain(String key) {
    if (!this.actions.reruns) return null;
    final blocks = this.actions.blocks;
    final turn = blocks.turnOf(key);
    if (turn == null) return null;
    if (blocks[turn].value.content case UserBlockContent(:final node)) {
      return (context) => this.actions.pastEffects(
        context,
        turn,
        verb: "Regenerate",
        act: () => this.actions.dispatch(
          rs.RegenerateIntent(chat: this.actions.chat, node: node),
        ),
      );
    }
    return null;
  }
}

/// The space around most blocks.
const EdgeInsets _rowPadding = EdgeInsets.symmetric(vertical: Space.s200);

/// The space around a block: more before a user's message, which starts a
/// turn, unless it only goes on from the last.
EdgeInsets _padding(BlockContent content) => switch (content) {
  UserBlockContent(continues: false) ||
  PendingSendBlockContent(
    continues: false,
  ) => const EdgeInsets.only(top: Space.s500, bottom: Space.s200),
  _ => _rowPadding,
};

/// A row of the chat's list, `padding` around it, in the chat's width.
class _BlockRow extends StatelessWidget {
  const _BlockRow({required this.padding, required this.child});

  final EdgeInsets padding;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: this.padding,
    child: ReadableWidth(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.s400),
        child: this.child,
      ),
    ),
  );
}

// --- Calls in a row that did the same thing, and a turn's steps --- //

/// A row of a chat's list: a [BlockRow], or a turn's [StepsRow].
sealed class ListRow {
  const ListRow();
}

/// A row of a chat's list, as its blocks from `start` to before `end`: one
/// block, or three or more calls in a row that did the same thing, with the
/// thoughts between them, which a [StackView] shows as one line.
final class BlockRow extends ListRow {
  const BlockRow(this.start, this.end);

  final int start;
  final int end;

  @override
  bool operator ==(Object other) =>
      other is BlockRow && other.start == this.start && other.end == this.end;

  @override
  int get hashCode => Object.hash(this.start, this.end);
}

/// A turn's calls, with the thoughts among them, as `rows`, which a
/// [StepsView] shows as one line until it is opened: how many `calls`, how
/// many of them `failed`, and once the turn is over, what the request that
/// block `message` starts cost.
final class StepsRow extends ListRow {
  const StepsRow({
    required this.rows,
    required this.calls,
    required this.failed,
    this.message,
  });

  final List<BlockRow> rows;
  final int calls;
  final int failed;
  final int? message;

  @override
  bool operator ==(Object other) =>
      other is StepsRow &&
      listEquals(other.rows, this.rows) &&
      other.calls == this.calls &&
      other.failed == this.failed &&
      other.message == this.message;

  @override
  int get hashCode => Object.hash(
    Object.hashAll(this.rows),
    this.calls,
    this.failed,
    this.message,
  );
}

/// The fewest calls in a row that fold into a stack.
const fewestRepeats = 3;

/// The rows of a chat whose blocks show `contents`, in order: each block
/// alone, but each run of calls that share their `repeats`, with the
/// thoughts between them, as one row if it has [fewestRepeats] calls. Any
/// other block ends a run.
List<BlockRow> foldRepeats(List<BlockContent> contents) {
  final rows = <BlockRow>[];
  for (var at = 0; at < contents.length;) {
    final end = _runEnd(contents, at);
    final calls = contents.getRange(at, end).where((c) => _repeats(c) != null);
    if (calls.length >= fewestRepeats) {
      rows.add(BlockRow(at, end));
    } else {
      // Each call after the first would start a shorter run.
      rows.addAll([for (var i = at; i < end; i++) BlockRow(i, i + 1)]);
    }
    at = end;
  }
  return rows;
}

/// Where the run that starts at `start` ends: after its last call, as a
/// thought after it isn't of it. A block that starts none ends its own.
int _runEnd(List<BlockContent> contents, int start) {
  final same = _repeats(contents[start]);
  if (same == null) return start + 1;
  var end = start + 1;
  for (var i = end; i < contents.length; i++) {
    if (contents[i] is ReasoningBlockContent) continue;
    if (_repeats(contents[i]) != same) break;
    end = i + 1;
  }
  return end;
}

/// What a call shares with others that did the same thing, if it may fold.
String? _repeats(BlockContent content) => switch (content) {
  ToolCallBlockContent(:final repeats) => repeats,
  _ => null,
};

/// The fewest calls a running turn makes before its steps fold.
const fewestRunningSteps = 4;

/// `rows`, of a chat whose blocks show `contents`, with each turn's steps
/// folded into one [StepsRow]: a finished turn's calls and thoughts from its
/// first to its last, and a running turn's but the newest, once it has made
/// [fewestRunningSteps] calls. They fold in the last's place, just above the
/// reply or the turn's end that follows them, and the other blocks among
/// them, such as an effect or an earlier reply, keep theirs. A call that
/// waits for the user is not a step. A turn is finished once a sent message
/// follows it, once a message on its way follows its end, or once nothing
/// runs, and its steps then hold its message.
List<ListRow> foldSteps(
  List<BlockContent> contents,
  List<BlockRow> rows, {
  required bool running,
}) {
  final folded = <ListRow>[];
  var turn = <BlockRow>[];
  int? message;
  for (final row in rows) {
    final content = contents[row.start];
    if (content is! UserBlockContent && content is! PendingSendBlockContent) {
      turn.add(row);
      continue;
    }
    final finished =
        content is UserBlockContent ||
        !running ||
        turn.any((row) => contents[row.start] is TurnEndBlockContent);
    folded
      ..addAll(
        finished
            ? _foldTurn(contents, turn, message: message)
            : _foldRunning(contents, turn),
      )
      ..add(row);
    message = content is UserBlockContent ? row.start : null;
    turn = [];
  }
  folded.addAll(
    running
        ? _foldRunning(contents, turn)
        : _foldTurn(contents, turn, message: message),
  );
  return folded;
}

/// A running turn's rows, its steps but the newest folded once it has made
/// [fewestRunningSteps] calls.
List<ListRow> _foldRunning(List<BlockContent> contents, List<BlockRow> turn) {
  bool isStep(BlockRow row) => _isStep(contents, row);
  final calls = turn.where(isStep).expand((row) => _callsOf(contents, row));
  if (calls.length < fewestRunningSteps) return turn;
  final newest = turn.lastIndexWhere(isStep);
  return [
    ..._foldTurn(contents, turn.sublist(0, newest)),
    ...turn.sublist(newest),
  ];
}

/// A finished turn's rows, its steps folded if it made a call, with
/// `message`, which starts its request.
List<ListRow> _foldTurn(
  List<BlockContent> contents,
  List<BlockRow> turn, {
  int? message,
}) {
  bool isStep(BlockRow row) => _isStep(contents, row);
  final first = turn.indexWhere(isStep);
  if (first < 0) return turn;

  final end = turn.lastIndexWhere(isStep) + 1;
  final span = turn.sublist(first, end);
  final steps = span.where(isStep).toList();
  final calls = steps.expand((row) => _callsOf(contents, row)).toList();
  if (calls.isEmpty) return turn;
  return [
    ...turn.sublist(0, first),
    ...span.where((row) => !isStep(row)),
    StepsRow(
      rows: steps,
      calls: calls.length,
      failed: calls.where((call) => call.status == ToolStatus.failed).length,
      message: message,
    ),
    ...turn.sublist(end),
  ];
}

/// The message of each request whose turn has no steps, by its turn's last
/// reply, or with none, by the note of a turn cut off, as indexes into
/// `contents`, which `rows` show: that reply's actions, or that note, show
/// what the request cost, as a turn's steps do otherwise.
Map<int, int> replyCosts(List<BlockContent> contents, List<ListRow> rows) {
  final costs = <int, int>{};
  int? message;
  int? reply;
  int? cut;
  void end() {
    if ((message, reply ?? cut) case (final int message, final int shows)) {
      costs[shows] = message;
    }
  }

  for (final row in rows) {
    // The turn's steps show what its request cost.
    if (row is! BlockRow) {
      message = null;
      continue;
    }
    final content = contents[row.start];
    if (content is UserBlockContent || content is PendingSendBlockContent) {
      end();
      message = content is UserBlockContent ? row.start : null;
      reply = null;
      cut = null;
    } else if (content is AssistantBlockContent) {
      reply = row.start;
    } else if (content case TurnEndBlockContent(outcome: CutTurnOutcome())) {
      cut = row.start;
    }
  }
  end();
  return costs;
}

/// What the request that block `message` starts cost, if it has a figure.
CostView? _costOf(Block message) => switch (message.content) {
  UserBlockContent(:final cost) => cost,
  _ => null,
};

/// Whether `row`, of blocks that show `contents`, folds into its turn's
/// steps.
bool _isStep(List<BlockContent> contents, BlockRow row) =>
    row.end - row.start > 1 ||
    switch (contents[row.start]) {
      // Keep Copy link in sight.
      ToolCallBlockContent(name: _shareDocument) => false,
      // A call that did something for good stays out, as an effect does.
      ToolCallBlockContent(:final status, :final effects) =>
        status != ToolStatus.waiting && effects.isEmpty,
      ReasoningBlockContent() => true,
      _ => false,
    };

/// The calls `row`, of blocks that show `contents`, shows.
Iterable<ToolCallBlockContent> _callsOf(
  List<BlockContent> contents,
  BlockRow row,
) => contents.getRange(row.start, row.end).whereType<ToolCallBlockContent>();

/// Opens the stack, or the turn's steps, keyed `key` in the list's
/// `storage`, as it next builds.
void openRow(BuildContext context, PageStorageBucket storage, String key) =>
    storage.writeState(context, true, identifier: (_Disclosure, key));

/// Calls in a row that did the same thing, closed until the user opens it:
/// the first call's icon, what they did, what each did it to, once each, how
/// many times, and if they failed, the status a failed call's card shows, in
/// a call's box; then, opened, each line under it as it shows outside a
/// stack, the thoughts between them too.
class StackView extends StatelessWidget {
  const StackView({
    super.key,
    required this.stackKey,
    required this.lines,
    required this.actions,
    this.stepped = false,
  });

  /// Its first call's key, with `-stack`, by which it keeps whether it is
  /// open as the run grows.
  final String stackKey;

  final List<ValueListenable<Block>> lines;
  final BlockActions actions;

  /// A row of a [StepsView], which sets it out.
  final bool stepped;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge(this.lines),
    builder: (context, _) {
      final calls = [
        for (final line in this.lines)
          if (line.value.content case final ToolCallBlockContent call) call,
      ];
      final p = LxPalette.of(context);
      final action = calls.first.title.action;
      final targets = {for (final call in calls) ?call.title.detail};
      // A stack's calls all failed, or none did.
      final failed = calls.first.status == ToolStatus.failed
          ? _failedLabel(calls)
          : null;
      final times = "${calls.length} times";
      final heard = "$action, $times";
      final stack = _Disclosure(
        boxed: true,
        label: failed == null ? heard : "$heard, ${failed.toLowerCase()}",
        header: Row(
          children: [
            SizedBox.square(
              dimension: 18,
              child: Center(child: ToolCallCard.kindIcon(calls.first.name, p)),
            ),
            const SizedBox(width: Space.s200),
            Expanded(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.baseline,
                textBaseline: TextBaseline.alphabetic,
                children: [
                  Flexible(
                    child: _ToolTitleLine(
                      title: ToolTitle(
                        action: action,
                        detail: targets.isEmpty ? null : targets.join(", "),
                      ),
                      waits: false,
                    ),
                  ),
                  // Past what they did it to, which a narrow row clips.
                  Text(
                    "${targets.isEmpty ? "  " : " · "}$times",
                    style: _ToolTitleLine.detailStyle(context),
                  ),
                ],
              ),
            ),
            if (failed != null) _CallStatus(text: failed, color: p.fgSecondary),
          ],
        ),
        child: _OpenedRows(
          children: [
            for (final line in this.lines)
              BlockView(
                key: ValueKey(line.value.key),
                block: line,
                actions: this.actions,
                last: false,
                stacked: true,
              ),
          ],
        ),
      );
      if (this.stepped) return stack;
      return _BlockRow(
        padding: const EdgeInsets.symmetric(vertical: Space.s200),
        child: stack,
      );
    },
  );
}

/// A turn's steps, closed until the user opens it: how many, and how many
/// failed; then, opened, each row under it as it shows outside.
class StepsView extends StatelessWidget {
  const StepsView({
    super.key,
    required this.stepsKey,
    required this.calls,
    required this.failed,
    required this.rows,
    this.message,
  });

  /// Its first block's key, with `-steps`, by which it keeps whether it is
  /// open.
  final String stepsKey;

  final int calls;
  final int failed;

  /// Its rows' widgets, each set out by this view.
  final List<Widget> rows;

  /// Once the turn is over, the message that starts its request, whose
  /// figure it shows.
  final ValueListenable<Block>? message;

  /// What a running turn's steps listen to: nothing.
  static final Listenable _unchanging = Listenable.merge(const []);

  // One shape, running or over, and with a figure or not, so that the
  // turn's end updates its rows rather than building them all again.
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: this.message ?? _unchanging,
    builder: (context, _) {
      final message = this.message?.value;
      return this.steps(context, message == null ? null : _costOf(message));
    },
  );

  /// The cost estimate appears above the steps when they are open.
  Widget steps(BuildContext context, CostView? cost) {
    final failed = this.failed == 0 ? "" : ", ${this.failed} failed";
    final calls = "${this.calls} step${this.calls == 1 ? "" : "s"}";
    final label = "$calls$failed";
    return _BlockRow(
      padding: EdgeInsets.symmetric(
        vertical: isDesktop ? Space.s200 : Space.s100,
      ),
      child: _Disclosure(
        minHeight: isDesktop ? 0 : 44,
        label: label,
        header: Text(
          label,
          style: context.fonts.fontUI.copyWith(
            color: LxPalette.of(context).fgSecondary,
            fontSize: Fonts.size200,
            fontVariations: [context.fonts.weightMedium],
          ),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (cost != null)
              CostSplit(
                cost: cost,
                // Close under the summary and, with the rows' own margin, well
                // above them, so that the split goes with the summary.
                padding: const EdgeInsets.only(
                  top: Space.s100,
                  bottom: Space.s200,
                ),
              ),
            _OpenedRows(children: this.rows),
          ],
        ),
      ),
    );
  }
}

/// The estimate and, when there were searches, what each part cost.
class CostSplit extends StatelessWidget {
  const CostSplit({super.key, required this.cost, required this.padding});

  final CostView cost;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) {
    final cost = this.cost;
    final count = NumberFormat.decimalPattern("en").format(cost.searches);
    final searches = cost.searches == 1
        ? "1 web search"
        : "$count web searches";
    final including = cost.searches == 0 ? "" : ", including $searches";
    return Padding(
      padding: this.padding,
      child: DefaultTextStyle.merge(
        style: context.fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: Fonts.size200,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s100,
          children: [
            Text("About ${cost.credits}$including."),
            const Text(
              "Rereading the chat can cost more when the model can't reuse earlier work.",
            ),
            if (cost.searches > 0)
              Text(
                "${cost.searchCredits} credits for searches and "
                "${cost.modelCredits} for the model.",
              ),
          ],
        ),
      ),
    );
  }
}

/// A stack's or a turn's steps' rows, once opened: set in under its header,
/// with a rule at their left.
class _OpenedRows extends StatelessWidget {
  const _OpenedRows({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Container(
    margin: const EdgeInsets.only(top: Space.s200, left: Space.s200),
    padding: const EdgeInsets.only(left: Space.s400),
    decoration: BoxDecoration(
      border: Border(
        left: BorderSide(color: LxPalette.of(context).border, width: 2),
      ),
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s200,
      children: this.children,
    ),
  );
}

// --- Messages --- //

/// The user's message, on the right, with copy, edit and rewind, the last in
/// a desktop row's menu.
class UserMessage extends StatelessWidget {
  const UserMessage({
    super.key,
    required this.blockKey,
    required this.user,
    required this.actions,
    required this.editing,
  });

  final String blockKey;
  final UserBlockContent user;
  final BlockActions actions;
  final bool editing;

  bool get shareable =>
      this.actions.sharesSnapshots && this.user.text.trim().isNotEmpty;

  /// Copy, if it has text, and Edit.
  List<MessageAction> frequentActions(BuildContext context) => [
    if (this.user.text.isNotEmpty)
      MessageAction(
        label: "Copy message",
        icon: LxIcons.copy,
        onPressed: () => copyText(context, this.user.text, what: "Message"),
      ),
    if (this.actions.reruns)
      MessageAction(
        label: "Edit message",
        icon: LxIcons.edit,
        onPressed: () => this.actions.onEdit(this.blockKey),
      ),
  ];

  /// Go back and Share snapshot.
  List<MessageAction> rareActions(BuildContext context) => [
    if (this.actions.reruns)
      MessageAction(
        label: "Go back to before this message",
        icon: LxIcons.rewind,
        onPressed: () => this.actions.pastEffects(
          context,
          this.blockKey,
          verb: "Go back",
          act: () => this.actions.dispatch(
            rs.RewindIntent(chat: this.actions.chat, node: this.user.node),
          ),
        ),
      ),
    if (this.shareable) this.actions.snapshotAction(this.user.node),
  ];

  @override
  Widget build(BuildContext context) {
    if (this.editing) {
      return EditMessage(
        initial: this.user.text,
        held: this.actions.held,
        onCancel: () => this.actions.onEdit(null),
        onSend: (text) => this.actions.pastEffects(
          context,
          this.blockKey,
          verb: "Edit",
          act: () {
            this.actions.onEdit(null);
            this.actions.dispatch(
              rs.EditIntent(
                chat: this.actions.chat,
                node: this.user.node,
                text: text,
              ),
            );
          },
        ),
      );
    }

    final frequent = this.frequentActions(context);
    final rare = this.rareActions(context);
    final messageActions = [...frequent, ...rare];
    final branches = this.user.branches;
    final hasBranches = branches != null && branches.count > 1;
    Widget message({List<MessageAction>? selection}) => _SentMessage(
      routine: this.user.routine,
      files: this.user.attachments,
      pictures: this.actions.attached,
      bubble: this.user.text.isEmpty
          ? null
          : _FoldedBubble(text: this.user.text, selection: selection),
    );

    // A phone: a long press offers the actions, as messaging apps do.
    if (!isDesktop) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Focus(
            skipTraversal: true,
            child: Builder(
              builder: (context) => GestureDetector(
                onLongPress: messageActions.isEmpty
                    ? null
                    : () {
                        if (this.shareable) Focus.of(context).requestFocus();
                        HapticFeedback.mediumImpact();
                        showMessageActions(context, messageActions);
                      },
                child: message(),
              ),
            ),
          ),
          if (hasBranches)
            BranchSwitcher(branches: branches, actions: this.actions),
        ],
      );
    }

    return HoverActions(
      alignment: CrossAxisAlignment.end,
      actions: frequent,
      more: (tooltip: "More for this message", actions: rare),
      focusMenuOnOpen: this.shareable,
      alwaysVisible: hasBranches,
      leading: [
        if (hasBranches)
          BranchSwitcher(branches: branches, actions: this.actions),
      ],
      child: message(selection: messageActions),
    );
  }
}

/// A user's message: the routine whose run sent it, if one did, over the
/// pictures it carries, then its other files, each a chip, over its text's
/// bubble.
class _SentMessage extends StatelessWidget {
  const _SentMessage({
    this.routine,
    required this.files,
    required this.pictures,
    required this.bubble,
  });

  final RoutineRef? routine;
  final List<AttachmentView> files;
  final AttachedPictures pictures;

  /// None for a message of files alone.
  final Widget? bubble;

  @override
  Widget build(BuildContext context) {
    bool drawn(AttachmentView file) => pictureTypes.contains(file.mediaType);
    final pictures = this.files.where(drawn).toList();
    final others = this.files.where((file) => !drawn(file)).toList();
    final parts = [
      if (pictures.isNotEmpty)
        MessagePictures(files: pictures, pictures: this.pictures),
      if (others.isNotEmpty) _MessageFiles(files: others),
      ?this.bubble,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (this.routine case final routine?) ...[
          Text(
            switch (routine.name) {
              final name? => "Routine: $name",
              null => "Routine",
            },
            style: context.fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              fontSize: Fonts.size100,
            ),
          ),
          const SizedBox(height: Space.s100),
        ],
        for (final (i, part) in parts.indexed) ...[
          if (i > 0) const SizedBox(height: Space.s200),
          part,
        ],
      ],
    );
  }
}

/// The files a user's message carries, on the right.
class _MessageFiles extends StatelessWidget {
  const _MessageFiles({required this.files});

  final List<AttachmentView> files;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => Align(
      alignment: Alignment.centerRight,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: constraints.maxWidth * 0.85),
        child: Wrap(
          alignment: WrapAlignment.end,
          spacing: Space.s200,
          runSpacing: Space.s200,
          children: [for (final file in this.files) SentFileChip(file: file)],
        ),
      ),
    ),
  );
}

/// A file a user's message carries, as a chip in its bubble's colour.
class SentFileChip extends StatelessWidget {
  const SentFileChip({super.key, required this.file});

  final AttachmentView file;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: LxPalette.of(context).userBubble,
      borderRadius: BorderRadius.circular(LxRadius.r300),
    ),
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: Space.s300,
        vertical: Space.s200,
      ),
      child: FileChip(file: this.file),
    ),
  );
}

/// A message's actions, in a sheet from the bottom.
Future<void> showMessageActions(
  BuildContext context,
  List<MessageAction> actions,
) => showModalBottomSheet<void>(
  context: context,
  builder: (context) => SafeArea(
    child: SingleChildScrollView(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final action in actions)
            ListTile(
              leading: Icon(action.icon),
              title: Text(action.label),
              onTap: () {
                Navigator.of(context).pop();
                action.onPressed();
              },
            ),
        ],
      ),
    ),
  ),
);

TextStyle _bubbleStyle(BuildContext context) =>
    context.fonts.fontBody.copyWith(color: LxPalette.of(context).foreground);

/// The user's message, on the right, at most 85% of the column wide.
class _Bubble extends StatelessWidget {
  const _Bubble({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => Align(
      alignment: Alignment.centerRight,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: constraints.maxWidth * 0.85),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: LxPalette.of(context).userBubble,
            borderRadius: BorderRadius.circular(LxRadius.r300),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: Space.s400,
              vertical: Space.s300 - 2,
            ),
            child: this.child,
          ),
        ),
      ),
    ),
  );
}

/// A long message as it shows cut: its start, and its lines in all.
typedef _Fold = ({String shown, int lines});

/// Past this many characters, a person's message shows cut.
const _foldChars = 4000;

/// Past this many lines, a person's message shows cut.
const _foldLines = 40;

/// `text` cut to its first [_foldLines] lines within [_foldChars]
/// characters, if it is longer. Reads only as far as it shows, but for one
/// count of the lines.
_Fold? _fold(String text) {
  var end = _foldChars;
  var at = -1;
  for (var line = 0; line < _foldLines; line++) {
    at = text.indexOf("\n", at + 1);
    if (at == -1 || at >= end) break;
  }
  if (at != -1 && at < end) end = at;
  if (text.length <= end) return null;

  // Not between a character's two halves.
  if (isHighSurrogate(text.codeUnitAt(end - 1))) end--;
  var lines = 1;
  for (var i = text.indexOf("\n"); i != -1; i = text.indexOf("\n", i + 1)) {
    lines++;
  }
  return (shown: text.substring(0, end), lines: lines);
}

/// A person's message in its bubble, cut if it is long, with "Show all"
/// under it. Open, its text lays out in [textPieces], so that a long line
/// is many short paragraphs. A selection stops at the cut, and between two
/// pieces leaves out the line break that parted them; Copy gives all of it.
class _FoldedBubble extends StatefulWidget {
  const _FoldedBubble({required this.text, this.selection});

  final String text;

  /// On a desktop, the actions a selection's menu offers.
  final List<MessageAction>? selection;

  @override
  State<_FoldedBubble> createState() => _FoldedBubbleState();
}

class _FoldedBubbleState extends State<_FoldedBubble> with _KeptOpen {
  late _Fold? fold = _fold(this.widget.text);

  /// The text in pieces, once open.
  List<String>? pieces;

  @override
  void didUpdateWidget(_FoldedBubble old) {
    super.didUpdateWidget(old);
    if (old.text == this.widget.text) return;
    this.fold = _fold(this.widget.text);
    this.pieces = null;
  }

  @override
  Widget build(BuildContext context) {
    final style = _bubbleStyle(context);
    final fold = this.fold;
    final Widget text = switch (fold) {
      null => Text(this.widget.text, style: style),
      _ when !this.open => Text(fold.shown, style: style),
      _ => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final piece in this.pieces ??= textPieces(this.widget.text))
            Text(piece, style: style),
        ],
      ),
    };
    final selection = this.widget.selection;
    final bubble = _Bubble(
      child: selection == null
          ? text
          : MessageSelection(actions: selection, child: text),
    );
    if (fold == null) return bubble;

    final count = NumberFormat.decimalPattern("en").format(fold.lines);
    final lines = fold.lines == 1 ? "1 line" : "$count lines";
    return Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      mainAxisSize: MainAxisSize.min,
      children: [
        bubble,
        TextButton(
          onPressed: this.toggle,
          style: TextButton.styleFrom(
            foregroundColor: LxPalette.of(context).link,
            minimumSize: const Size(0, 36),
            visualDensity: VisualDensity.compact,
          ),
          child: Text(this.open ? "Show less" : "Show all ($lines)"),
        ),
      ],
    );
  }
}

/// A message on its way, until its home takes it.
class _PendingSend extends StatelessWidget {
  const _PendingSend({
    required this.text,
    required this.files,
    required this.pictures,
    required this.wait,
  });

  final String text;
  final List<AttachmentView> files;
  final AttachedPictures pictures;

  /// What it waits for, if anything.
  final SendWait? wait;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      Opacity(
        opacity: 0.6,
        child: _SentMessage(
          files: this.files,
          pictures: this.pictures,
          bubble: this.text.isEmpty ? null : _FoldedBubble(text: this.text),
        ),
      ),
      if (this.wait case final wait?) ...[
        const SizedBox(height: Space.s100),
        _SendWaitLine(wait: wait),
      ],
    ],
  );
}

/// What a message on its way waits for.
class _SendWaitLine extends StatelessWidget {
  const _SendWaitLine({required this.wait});

  final SendWait wait;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (this.wait.busy) ...[
          Icon(LxIcons.pending, size: 14, color: p.fgTertiary),
          const SizedBox(width: Space.s100),
        ],
        Text(
          this.wait.label,
          style: context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            fontSize: Fonts.size100,
          ),
        ),
      ],
    );
  }
}

/// The user's message being edited, in place: sending it makes a new
/// branch.
class EditMessage extends StatefulWidget {
  const EditMessage({
    super.key,
    required this.initial,
    this.held = false,
    required this.onCancel,
    required this.onSend,
  });

  final String initial;
  final bool held;
  final VoidCallback onCancel;
  final ValueChanged<String> onSend;

  @override
  State<EditMessage> createState() => _EditMessageState();
}

class _EditMessageState extends State<EditMessage> {
  late final TextEditingController controller = TextEditingController(
    text: this.widget.initial,
  );

  /// A paste refused for taking the text past [maxMessage], until the text
  /// next changes.
  bool pasteRefused = false;

  /// Past [maxMessage], which the core would refuse.
  bool get tooLong => this.controller.text.length > maxMessage;

  bool get canSend =>
      !this.widget.held &&
      this.controller.text.trim().isNotEmpty &&
      !this.tooLong;

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  void send() {
    if (!this.canSend) return;
    this.widget.onSend(this.controller.text.trim());
  }

  /// An Enter that doesn't send falls through to the field, which breaks the
  /// line.
  KeyEventResult onKey(FocusNode _, KeyEvent event) {
    if (!sendsMessage(event, this.controller.value, SendKey.at(this.context))) {
      return KeyEventResult.ignored;
    }
    this.send();
    return KeyEventResult.handled;
  }

  void onChanged(String _) => this.setState(() => this.pasteRefused = false);

  void onPaste(String _) => this.setState(() => this.pasteRefused = true);

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): this.widget.onCancel,
      },
      child: Container(
        decoration: BoxDecoration(
          color: p.surface,
          borderRadius: BorderRadius.circular(LxRadius.r300),
          border: Border.all(color: p.fgTertiary),
        ),
        padding: const EdgeInsets.fromLTRB(
          Space.s400,
          Space.s200,
          Space.s200,
          Space.s200,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Focus(
              canRequestFocus: false,
              skipTraversal: true,
              onKeyEvent: this.onKey,
              child: TextField(
                controller: this.controller,
                autofocus: true,
                onChanged: this.onChanged,
                inputFormatters: [OverCapPaste(this.onPaste)],
                minLines: 1,
                maxLines: 12,
                style: _bubbleStyle(context),
                decoration: const InputDecoration(
                  filled: false,
                  border: InputBorder.none,
                  enabledBorder: InputBorder.none,
                  focusedBorder: InputBorder.none,
                  contentPadding: EdgeInsets.symmetric(vertical: Space.s200),
                ),
              ),
            ),
            if (this.tooLong || this.pasteRefused)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.s200),
                child: ErrorLine(
                  "This message is too long. A message can have at most "
                  "${NumberFormat.decimalPattern("en").format(maxMessage)} "
                  "characters.",
                ),
              ),
            OverflowBar(
              overflowAlignment: OverflowBarAlignment.end,
              spacing: Space.s200,
              children: [
                TextButton(
                  onPressed: this.widget.onCancel,
                  child: const Text("Cancel"),
                ),
                FilledButton(
                  onPressed: this.canSend ? this.send : null,
                  style: FilledButton.styleFrom(
                    minimumSize: const Size(64, 36),
                    padding: const EdgeInsets.symmetric(horizontal: Space.s400),
                    textStyle: context.fonts.fontButton.copyWith(
                      fontSize: Fonts.size200,
                    ),
                  ),
                  child: const Text("Send"),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// The agent's reply, with copy, regenerate, fork and report, the last two in
/// its row's menu. A completed reply can offer Share snapshot on its own.
/// A turn's last reply shows its request cost if `request` has a figure and
/// no steps show it.
class AssistantMessage extends StatelessWidget {
  const AssistantMessage({
    super.key,
    required this.blockKey,
    required this.reply,
    required this.actions,
    this.request,
  });

  final String blockKey;
  final AssistantBlockContent reply;
  final BlockActions actions;

  /// The message that starts the request, as [BlockView] says.
  final ValueListenable<Block>? request;

  /// Copy and Regenerate.
  List<MessageAction> frequentActions(BuildContext context) => [
    MessageAction(
      label: "Copy reply",
      icon: LxIcons.copy,
      onPressed: () =>
          copyText(context, markdownText(this.reply.markdown), what: "Reply"),
    ),
    if (this.actions.reruns)
      MessageAction(
        label: "Regenerate reply",
        icon: LxIcons.regenerate,
        // It runs the whole turn again.
        onPressed: () => this.actions.pastEffects(
          context,
          this.actions.blocks.turnOf(this.blockKey) ?? this.blockKey,
          verb: "Regenerate",
          act: () => this.actions.dispatch(
            rs.RegenerateIntent(chat: this.actions.chat, node: this.reply.node),
          ),
        ),
      ),
  ];

  /// Fork and Report.
  List<MessageAction> rareActions(BuildContext context) => [
    MessageAction(
      label: "New chat from here",
      icon: LxIcons.fork,
      onPressed: () => this.actions.pastEffects(
        context,
        this.blockKey,
        verb: "Start a new chat",
        sends: false,
        act: () => (this.actions.onFork ?? this.actions.dispatch)(
          rs.ForkIntent(chat: this.actions.chat, node: this.reply.node),
        ),
      ),
    ),
    MessageAction(
      label: report.action,
      icon: LxIcons.report,
      onPressed: () => unawaited(
        showDialog<void>(
          context: context,
          builder: (_) =>
              _ReportDialog(node: this.reply.node, report: this.actions.report),
        ),
      ),
    ),
  ];

  @override
  Widget build(BuildContext context) => _RequestCost(
    request: this.request,
    builder: (figure, split) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        this.message(context, figure, opened: split != null),
        ?split,
      ],
    ),
  );

  /// The reply and its actions, `figure` last among them, which show while
  /// its split is `opened`, so that it can close it.
  Widget message(BuildContext context, Widget? figure, {required bool opened}) {
    final p = LxPalette.of(context);
    final streaming = this.reply.streaming;
    const none = <MessageAction>[];
    final frequent = streaming ? none : this.frequentActions(context);
    final endsTurn = this.actions.blocks.endsTurn(this.blockKey);
    final shareable =
        !streaming &&
        this.actions.sharesSnapshots &&
        this.reply.markdown.isNotEmpty;
    final rare = [
      if (!streaming && endsTurn && !this.actions.incognito)
        ...this.rareActions(context),
      if (shareable) this.actions.snapshotAction(this.reply.node),
    ];
    final branches = this.reply.branches;
    // One shape, streaming or not, and with a figure or not, so that a
    // stream's end updates the reply's widgets rather than building them all
    // again.
    return HoverActions(
      alignment: CrossAxisAlignment.start,
      actions: endsTurn ? frequent : none,
      actionStyle: isDesktop ? null : phoneIconTarget,
      more: (tooltip: "More for this reply", actions: rare),
      focusMenuOnOpen: shareable,
      alwaysVisible:
          streaming ||
          opened ||
          this.actions.blocks.lastReply == this.blockKey ||
          this.actions.blocks.endsCutTurn(this.blockKey) ||
          branches != null,
      leading: [
        if (streaming)
          const Padding(
            padding: EdgeInsets.only(top: Space.s100),
            child: StreamingDot(),
          ),
        if (branches != null && branches.count > 1)
          BranchSwitcher(branches: branches, actions: this.actions),
      ],
      trailing: [
        if (endsTurn &&
            this.reply.model.isNotEmpty &&
            this.reply.model != this.actions.chatModel)
          Flexible(
            child: Padding(
              padding: const EdgeInsets.only(left: Space.s200),
              // The list can come after the reply.
              child: ValueListenableBuilder(
                valueListenable: this.actions.models,
                builder: (context, _, _) => Text(
                  this.actions.modelName(this.reply.model),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size100,
                  ),
                ),
              ),
            ),
          ),
        if (figure != null) Flexible(child: figure),
      ],
      child: MessageSelection(
        actions: [...frequent, ...rare],
        child: PacedMarkdown(
          blocks: this.reply.markdown,
          streaming: streaming,
          breaks: true,
          blockKey: this.blockKey,
          onFile: this.actions.onFile,
        ),
      ),
    );
  }
}

/// Opens the estimate beneath a reply or the note that closes its turn.
class _RequestCost extends StatefulWidget {
  const _RequestCost({required this.request, required this.builder});

  final ValueListenable<Block>? request;
  final Widget Function(Widget? figure, Widget? split) builder;

  @override
  State<_RequestCost> createState() => _RequestCostState();
}

/// Keeps the estimate live while its disclosure is open or closed.
class _RequestCostState extends State<_RequestCost> with _KeptOpen {
  @override
  void initState() {
    super.initState();
    this.widget.request?.addListener(this.changed);
  }

  @override
  void didUpdateWidget(_RequestCost old) {
    super.didUpdateWidget(old);
    if (old.request == this.widget.request) return;
    old.request?.removeListener(this.changed);
    this.widget.request?.addListener(this.changed);
  }

  @override
  void dispose() {
    this.widget.request?.removeListener(this.changed);
    super.dispose();
  }

  void changed() => this.setState(() {});

  void press() {
    DisclosureToggled(this.context).dispatch(this.context);
    this.toggle();
  }

  @override
  Widget build(BuildContext context) {
    final request = this.widget.request;
    final cost = request == null ? null : _costOf(request.value);
    if (cost == null) return this.widget.builder(null, null);
    final target = isDesktop
        ? const ButtonStyle(
            minimumSize: WidgetStatePropertyAll(Size(0, Space.s600)),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            visualDensity: VisualDensity.standard,
          )
        : phoneIconTarget;
    final figure = Semantics(
      container: true,
      label: "Reply cost",
      button: true,
      expanded: this.open,
      onTap: this.press,
      excludeSemantics: true,
      child: TextButton(
        onPressed: this.press,
        style: target.merge(
          TextButton.styleFrom(
            foregroundColor: LxPalette.of(context).fgSecondary,
            padding: EdgeInsets.zero,
            textStyle: context.fonts.fontUI.copyWith(fontSize: Fonts.size100),
          ),
        ),
        child: const Text("Reply cost"),
      ),
    );
    const padding = EdgeInsets.only(top: Space.s100);
    return this.widget.builder(
      figure,
      this.open ? CostSplit(cost: cost, padding: padding) : null,
    );
  }
}

/// Reports reply `node` to Lexe, with what the person writes of it. A
/// failure says why and leaves it open; once sent, it closes and says so.
class _ReportDialog extends StatefulWidget {
  const _ReportDialog({required this.node, required this.report});

  final String node;
  final ReportReply report;

  @override
  State<_ReportDialog> createState() => _ReportDialogState();
}

class _ReportDialogState extends State<_ReportDialog> {
  final TextEditingController note = TextEditingController();

  bool sending = false;

  /// Why the last send failed.
  String? failed;

  @override
  void dispose() {
    this.note.dispose();
    super.dispose();
  }

  Future<void> send() async {
    this.setState(() {
      this.sending = true;
      this.failed = null;
    });
    final error = await this.widget.report(this.widget.node, this.note.text);
    if (!this.mounted) return;
    if (error != null) {
      this.setState(() {
        this.sending = false;
        this.failed = error.message;
      });
      return;
    }
    final show = noticeSender(this.context);
    Navigator.of(this.context).pop();
    show(
      SnackBar(content: Text(report.sent), width: isDesktop ? 280 : null),
      replace: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final compact = AppAlertDialog.shortAboveKeyboard(context);
    return PopScope(
      canPop: !this.sending,
      child: AppAlertDialog(
        title: Text(report.title),
        content: SizedBox(
          width: 380,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                report.body,
                style: context.fonts.fontUI.copyWith(
                  color: LxPalette.of(context).fgSecondary,
                  height: 1.4,
                ),
              ),
              const SizedBox(height: Space.s400),
              WordedField(
                label: report.note,
                field: (decoration) => TextField(
                  controller: this.note,
                  enabled: !this.sending,
                  minLines: compact ? 1 : 3,
                  maxLines: compact ? 2 : 6,
                  textCapitalization: TextCapitalization.sentences,
                  decoration: decoration,
                ),
              ),
              if (this.failed case final failed?) ...[
                const SizedBox(height: Space.s300),
                ErrorLine(failed),
              ],
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: this.sending ? null : () => Navigator.of(context).pop(),
            child: Text(report.cancel),
          ),
          FilledButton(
            onPressed: this.sending ? null : this.send,
            style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
            child: this.sending ? const Spinner(size: 16) : Text(report.send),
          ),
        ],
      ),
    );
  }
}

/// A pulsing dot after a reply that is still being written.
class StreamingDot extends StatefulWidget {
  const StreamingDot({super.key});

  @override
  State<StreamingDot> createState() => _StreamingDotState();
}

class _StreamingDotState extends State<StreamingDot>
    with SingleTickerProviderStateMixin {
  late final AnimationController controller = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 900),
  )..repeat(reverse: true);

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => FadeTransition(
    opacity: Tween(begin: 0.25, end: 1.0).animate(this.controller),
    child: Container(
      width: 10,
      height: 10,
      decoration: BoxDecoration(
        color: LxPalette.of(context).foreground,
        shape: BoxShape.circle,
      ),
    ),
  );
}

/// An action on a message, in its row of buttons and its context menu.
class MessageAction {
  const MessageAction({
    required this.label,
    required this.icon,
    required this.onPressed,
  });

  final String label;
  final IconData icon;
  final VoidCallback onPressed;
}

/// A message's own selection, so that each message is selected and copied on
/// its own, with its actions in the selection's context menu.
class MessageSelection extends StatelessWidget {
  const MessageSelection({
    super.key,
    required this.actions,
    required this.child,
  });

  final List<MessageAction> actions;
  final Widget child;

  @override
  Widget build(BuildContext context) => SelectionArea(
    contextMenuBuilder: (context, region) =>
        AdaptiveTextSelectionToolbar.buttonItems(
          anchors: region.contextMenuAnchors,
          buttonItems: [
            ...region.contextMenuButtonItems,
            for (final action in this.actions)
              ContextMenuButtonItem(
                label: action.label,
                onPressed: () {
                  ContextMenuController.removeAny();
                  action.onPressed();
                },
              ),
          ],
        ),
    child: this.child,
  );
}

/// A message with a row of action buttons under it, then a menu of the rarer
/// ones, which show on hover, on keyboard focus, while the menu is open or,
/// as a touch has no hover, on a tap of the message, unless `alwaysVisible`.
/// Hidden, they keep their space, and still take the keys and a screen
/// reader.
class HoverActions extends StatefulWidget {
  const HoverActions({
    super.key,
    required this.alignment,
    required this.actions,
    this.actionStyle,
    this.more,
    this.focusMenuOnOpen = false,
    required this.alwaysVisible,
    this.leading = const [],
    this.trailing = const [],
    required this.child,
  });

  final CrossAxisAlignment alignment;
  final List<MessageAction> actions;

  /// Overrides the compact targets for the actions and their more button.
  final ButtonStyle? actionStyle;

  /// The tooltip and actions of a menu after [actions], if it has any.
  final ({String tooltip, List<MessageAction> actions})? more;

  /// Gives the more button focus when it opens its menu.
  final bool focusMenuOnOpen;
  final bool alwaysVisible;
  final List<Widget> leading;
  final List<Widget> trailing;
  final Widget child;

  @override
  State<HoverActions> createState() => _HoverActionsState();
}

class _HoverActionsState extends State<HoverActions> {
  static const double iconSize = 17;

  bool hovered = false;
  bool focused = false;
  bool tapped = false;
  bool menuOpen = false;

  /// Where and when a touch went down on the message, to tell a tap.
  (Offset, Duration)? touched;

  void touchUp(PointerUpEvent up) {
    final touched = this.touched;
    this.touched = null;
    if (touched == null) return;
    final (at, since) = touched;
    final moved = (up.position - at).distance >= kTouchSlop;
    if (moved || up.timeStamp - since >= kLongPressTimeout) return;
    this.setState(() => this.tapped = !this.tapped);
  }

  /// A choice from the menu may close the message's view, as a fork does.
  void setMenuOpen(bool open) {
    if (this.mounted) this.setState(() => this.menuOpen = open);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final visible =
        this.widget.alwaysVisible ||
        this.hovered ||
        this.focused ||
        this.tapped ||
        this.menuOpen;
    final row = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ...this.widget.leading,
        for (final action in this.widget.actions)
          IconButton(
            tooltip: action.label,
            onPressed: action.onPressed,
            style:
                this.widget.actionStyle ??
                const ButtonStyle(visualDensity: VisualDensity.compact),
            iconSize: iconSize,
            color: p.fgSecondary,
            icon: Icon(action.icon),
          ),
        if (this.widget.more case (
          :final tooltip,
          :final actions,
        ) when actions.isNotEmpty)
          MoreMenu(
            tooltip: tooltip,
            items: [
              for (final action in actions)
                MoreMenuItem(action.icon, action.label, action.onPressed),
            ],
            color: p.fgSecondary,
            iconSize: iconSize,
            visualDensity: VisualDensity.compact,
            style: this.widget.actionStyle,
            focusOnOpen: this.widget.focusMenuOnOpen,
            onOpened: () => this.setMenuOpen(true),
            onClosed: () => this.setMenuOpen(false),
          ),
        ...this.widget.trailing,
      ],
    );
    return MouseRegion(
      onEnter: (_) => this.setState(() => this.hovered = true),
      onExit: (_) => this.setState(() => this.hovered = false),
      child: Column(
        crossAxisAlignment: this.widget.alignment,
        children: [
          // A listener, as the message's selection would win a tap.
          Listener(
            onPointerDown: (down) {
              if (down.kind != PointerDeviceKind.touch) return;
              this.touched = (down.position, down.timeStamp);
            },
            onPointerUp: this.touchUp,
            onPointerCancel: (_) => this.touched = null,
            child: this.widget.child,
          ),
          // The taller reply actions use the space beneath the message.
          if (this.widget.actionStyle == null)
            const SizedBox(height: Space.s100),
          // Hidden actions keep their space, so showing them moves nothing.
          Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onFocusChange: (focused) =>
                this.setState(() => this.focused = focused),
            child: Visibility.maintain(
              visible: visible,
              child: _NoPointer(ignoring: !visible, child: row),
            ),
          ),
        ],
      ),
    );
  }
}

/// Its child, which no pointer reaches while `ignoring`. [IgnorePointer]
/// would also block a screen reader's taps.
class _NoPointer extends SingleChildRenderObjectWidget {
  const _NoPointer({required this.ignoring, required super.child});

  final bool ignoring;

  @override
  _RenderNoPointer createRenderObject(BuildContext context) =>
      _RenderNoPointer(this.ignoring);

  @override
  void updateRenderObject(BuildContext context, _RenderNoPointer render) =>
      render.ignoring = this.ignoring;
}

class _RenderNoPointer extends RenderProxyBox {
  _RenderNoPointer(this.ignoring);

  bool ignoring;

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      !this.ignoring && super.hitTest(result, position: position);
}

/// `‹ 2 / 3 ›`: which of a message's branches shows, and the others.
class BranchSwitcher extends StatelessWidget {
  const BranchSwitcher({
    super.key,
    required this.branches,
    required this.actions,
  });

  final Branches branches;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    Widget arrow(IconData icon, String tooltip, String? node) => IconButton(
      tooltip: tooltip,
      visualDensity: VisualDensity.compact,
      iconSize: 18,
      color: p.fgSecondary,
      onPressed: node == null
          ? null
          : () => this.actions.dispatch(
              rs.ShowBranchIntent(chat: this.actions.chat, node: node),
            ),
      icon: Icon(icon),
    );
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        arrow(LxIcons.chevronLeft, "Previous version", this.branches.previous),
        Text(
          "${this.branches.index + 1} / ${this.branches.count}",
          style: context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            fontSize: Fonts.size100,
            fontFeatures: [Fonts.featTabularNumbers],
          ),
        ),
        arrow(LxIcons.chevronRight, "Next version", this.branches.next),
      ],
    );
  }
}

// --- The agent's work --- //

/// The key of the block or stack `context` is in, if it is in a [BlockView]
/// or a [StackView]: the nearest, as a stack's lines are blocks.
String? _blockKeyOf(BuildContext context) {
  String? key;
  context.visitAncestorElements((element) {
    key = switch (element.widget) {
      BlockView(:final block) => block.value.key,
      StackView(:final stackKey) => stackKey,
      StepsView(:final stepsKey) => stepsKey,
      _ => null,
    };
    return key == null;
  });
  return key;
}

/// Whether a part of a block is open: closed until the user opens it. In a
/// [BlockView] or a [StackView], whether it is open is kept in the list's
/// [PageStorage] by the block's key and the widget's type, so that it
/// outlives its widgets, as when the block scrolls out of the list and back,
/// and read from there as it builds, so that the list can open it. Two of a
/// type in one block would share it.
mixin _KeptOpen<T extends StatefulWidget> on State<T> {
  late final String? _blockKey = _blockKeyOf(this.context);

  /// Whether it is open, while the list keeps it nowhere.
  bool _open = false;

  bool get open =>
      this._storage?.readState(this.context, identifier: this._storageId)
          as bool? ??
      this._open;

  /// The list's storage, unless it is outside a block.
  PageStorageBucket? get _storage =>
      this._blockKey == null ? null : PageStorage.maybeOf(this.context);

  /// Its identifier there. A [PageStorageKey] on the block would serve too,
  /// but scrollables under it would then share its slot.
  Object get _storageId => (T, this._blockKey);

  void toggle() {
    final open = !this.open;
    this.setState(() => this._open = open);
    this._storage?.writeState(this.context, open, identifier: this._storageId);
  }
}

/// Sent up the tree as the user presses a header to open or close what is
/// under it, from the header's `context`, so that the chat's list holds the
/// header still as its block resizes.
class DisclosureToggled extends Notification {
  const DisclosureToggled(this.context);

  final BuildContext context;
}

/// A header that opens and closes what is under it, kept as [_KeptOpen]
/// says.
class _Disclosure extends StatefulWidget {
  const _Disclosure({
    required this.header,
    required this.child,
    this.boxed = false,
    this.label,
    this.minHeight = 0,
    this.open = false,
  });

  /// The space around the header, in what the user presses.
  static const EdgeInsets headerPadding = EdgeInsets.symmetric(
    vertical: Space.s100,
  );

  final Widget header;
  final Widget child;
  final double minHeight;

  /// Whether it is open at first, until the user chooses.
  final bool open;

  /// The header is in a call's box, and what it opens under the box.
  final bool boxed;

  /// What a screen reader says of the header, in place of its words, with
  /// whether it is open.
  final String? label;

  @override
  State<_Disclosure> createState() => _DisclosureState();
}

class _DisclosureState extends State<_Disclosure> with _KeptOpen {
  @override
  void initState() {
    super.initState();
    this._open = this.widget.open;
  }

  void press() {
    DisclosureToggled(this.context).dispatch(this.context);
    this.toggle();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final label = this.widget.label;
    Widget header = InkWell(
      borderRadius: BorderRadius.circular(LxRadius.r200),
      onTap: this.press,
      child: Container(
        constraints: BoxConstraints(minHeight: this.widget.minHeight),
        padding: _Disclosure.headerPadding,
        child: Row(
          children: [
            Expanded(child: this.widget.header),
            AnimatedRotation(
              turns: this.open ? 0.5 : 0.0,
              duration: const Duration(milliseconds: 150),
              child: Icon(LxIcons.chevronDown, size: 18, color: p.fgSecondary),
            ),
          ],
        ),
      ),
    );
    if (label != null) {
      header = Semantics(
        label: label,
        button: true,
        expanded: this.open,
        onTap: this.press,
        excludeSemantics: true,
        child: header,
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (this.widget.boxed) _CallBox(child: header) else header,
        AnimatedSize(
          duration: const Duration(milliseconds: 150),
          alignment: Alignment.topCenter,
          child: this.open ? this.widget.child : const SizedBox.shrink(),
        ),
      ],
    );
  }
}

/// A small icon and a line of secondary text.
class _IconLabel extends StatelessWidget {
  const _IconLabel({
    required this.icon,
    required this.label,
    this.busy = false,
    this.color,
    this.iconColor,
    this.wraps = false,
  });

  static const double _iconSize = 18;
  static const double _gap = Space.s200;

  /// How far the label starts from the left, past the icon.
  static const double labelIndent = _iconSize + _gap;

  final IconData icon;
  final String label;
  final bool busy;
  final Color? color;
  final Color? iconColor;

  /// Whether a label too long for one line goes on to more, not cut short.
  final bool wraps;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.color ?? p.fgSecondary;
    final iconColor = this.iconColor ?? color;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        SizedBox.square(
          dimension: _iconSize,
          child: Center(
            child: this.busy
                ? Spinner(size: 13, color: iconColor)
                : Icon(this.icon, size: _iconSize, color: iconColor),
          ),
        ),
        const SizedBox(width: _gap),
        Flexible(
          child: Text(
            this.label,
            overflow: this.wraps ? null : TextOverflow.ellipsis,
            style: context.fonts.fontUI.copyWith(
              color: color,
              fontSize: Fonts.size200,
              fontVariations: [context.fonts.weightMedium],
            ),
          ),
        ),
      ],
    );
  }
}

/// The agent's reasoning: closed unless the user opens it.
class _Reasoning extends StatelessWidget {
  const _Reasoning({required this.reasoning, required this.actions});

  final ReasoningBlockContent reasoning;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final thought = _Disclosure(
      header: _IconLabel(
        icon: LxIcons.reasoning,
        label: this.reasoning.streaming ? "Thinking" : "Reasoning",
        busy: this.reasoning.streaming,
      ),
      child: Container(
        margin: const EdgeInsets.only(top: Space.s200, left: Space.s200),
        padding: const EdgeInsets.only(left: Space.s400),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: p.border, width: 2)),
        ),
        child: _ThoughtScroll(
          streaming: this.reasoning.streaming,
          child: MessageSelection(
            actions: const [],
            child: PacedMarkdown(
              blocks: this.reasoning.markdown,
              streaming: this.reasoning.streaming,
              color: p.fgSecondary,
              breaks: true,
              blockKey: _blockKeyOf(context),
              onFile: this.actions.onFile,
            ),
          ),
        ),
      ),
    );
    // A turn that shows only a thought has its versions under it.
    final branches = this.reasoning.branches;
    if (branches == null) return thought;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        thought,
        BranchSwitcher(branches: branches, actions: this.actions),
      ],
    );
  }
}

/// An opened thought's text, `child`, which scrolls on its own once it is too
/// tall. While the agent still thinks, it follows the text's end, from its
/// opening and until the user scrolls up, as the chat follows its own.
class _ThoughtScroll extends StatefulWidget {
  const _ThoughtScroll({required this.streaming, required this.child});

  final bool streaming;
  final Widget child;

  @override
  State<_ThoughtScroll> createState() => _ThoughtScrollState();
}

class _ThoughtScrollState extends State<_ThoughtScroll> {
  final ScrollController controller = ScrollController();

  /// Whether it is at its text's end, as of the last scroll, and so follows it.
  late bool stuck = this.widget.streaming;

  /// How near its text's end it still follows it.
  static const double threshold = 32.0;

  @override
  void dispose() {
    this.controller.dispose();
    super.dispose();
  }

  bool onScroll(ScrollUpdateNotification notification) {
    if (notification.depth != 0) return false;
    this.stuck = notification.metrics.extentAfter <= threshold;
    return false;
  }

  /// Follows the text as it grows, but never takes it from under a finger.
  bool onGrown(ScrollMetricsNotification notification) {
    if (notification.depth != 0 || !this.stuck) return false;
    final position = this.controller.position;
    if (position.extentAfter > 0.0 && !position.isScrollingNotifier.value) {
      position.jumpTo(position.maxScrollExtent);
    }
    return false;
  }

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxHeight: 320),
    child: NotificationListener<ScrollUpdateNotification>(
      onNotification: this.onScroll,
      child: NotificationListener<ScrollMetricsNotification>(
        onNotification: this.onGrown,
        child: FadedEdges(
          axis: Axis.vertical,
          child: SingleChildScrollView(
            controller: this.controller,
            child: this.widget.child,
          ),
        ),
      ),
    ),
  );
}

/// The arguments of a call, as indented JSON if they are JSON.
String _prettyJson(String json) {
  try {
    return const JsonEncoder.withIndent("  ").convert(jsonDecode(json));
  } on FormatException {
    return json;
  }
}

/// A tool call, closed until the user opens it: what it does, its status,
/// why it failed and the files it gave back; opened, its arguments and
/// output, which for a finished web call is what it found.
class ToolCallCard extends StatelessWidget {
  const ToolCallCard({super.key, required this.call, required this.actions});

  final ToolCallBlockContent call;
  final BlockActions actions;

  /// Each tool's icon, by the agent's tool names and the fake's, in the
  /// order of the web client's `ICONS` in `tool.ts`.
  static const Map<String, IconData> _icons = {
    "shell": LxIcons.terminal,
    "read": LxIcons.file,
    _shareDocument: LxIcons.link,
    "write": LxIcons.file,
    "edit": LxIcons.file,
    "list": LxIcons.folder,
    "search": LxIcons.search,
    "read_file": LxIcons.file,
    "write_file": LxIcons.file,
    "remember": LxIcons.memory,
    "edit_memory": LxIcons.memory,
    "change_memory": LxIcons.memory,
    "bump_memory": LxIcons.memory,
    "forget_memory": LxIcons.memory,
    "set_about_user": LxIcons.person,
    "web_search": LxIcons.search,
    "read_page": LxIcons.file,
    "browser_open": LxIcons.file,
    "browser_read": LxIcons.file,
    "browser_click": LxIcons.pointer,
    "browser_type": LxIcons.edit,
    "browser_choose": LxIcons.pointer,
    "browser_key": LxIcons.keyboard,
    "browser_back": LxIcons.chevronLeft,
    "browser_upload": LxIcons.upload,
    "browser_tabs": LxIcons.copy,
    "read_skill": LxIcons.file,
    "search_cloud_files": LxIcons.search,
    "list_cloud_folder": LxIcons.folder,
    "read_cloud_file": LxIcons.file,
    "save_cloud_file": LxIcons.download,
    "upload_cloud_file": LxIcons.upload,
  };

  /// The icon of a call of tool `name`.
  static Icon kindIcon(String? name, LxPalette p) =>
      Icon(_icons[name] ?? LxIcons.tool, size: 16, color: p.fgTertiary);

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final call = this.call;
    // A working call's title says what it does, so its spinner shows alone,
    // and from 5 s with its clock. Only a call that waits for the user, or
    // that they denied, has a mark of its own; any other shows its kind. A
    // failure is routine, as the agent tries another way, so it is said in
    // no color: "Failed", or the exit status of a command that ran.
    final code = call.exitCode;
    final kind = kindIcon(call.name, p);
    Icon mark(IconData icon, Color color) =>
        Icon(icon, size: 18, color: color, fill: 1);
    final (lead, color, status) = switch (call.status) {
      ToolStatus.writing || ToolStatus.running => (
        Spinner(size: 13, color: p.fgSecondary, label: "Working"),
        p.fgSecondary,
        null,
      ),
      ToolStatus.waiting => (
        mark(LxIcons.pending, p.warning),
        p.warning,
        "Waiting for you",
      ),
      ToolStatus.denied => (
        mark(LxIcons.deny, p.fgTertiary),
        p.fgSecondary,
        "Denied",
      ),
      ToolStatus.done => (kind, p.fgSecondary, null),
      ToolStatus.failed => (kind, p.fgSecondary, _failedLabel([call])),
    };

    final text = call.output
        .whereType<TextOutputPart>()
        .map((part) => part.text)
        .join();
    final files = call.output.whereType<FileOutputPart>().map(
      (part) => part.file,
    );
    final web = webResult(call.name, call.status, text);
    final failure = call.status == ToolStatus.failed
        ? whyFailed(call.name, code, failureText(call.name, call.status, text))
        : null;

    // A failed call may still have done something, such as a mail that may
    // have gone, which its title doesn't say.
    final notes = [
      ?failure,
      if (call.status == ToolStatus.failed) ...call.effects.map((e) => e.what),
    ];

    final branches = call.branches;
    final approval = this.actions.blocks.approvalOf(call.node);
    final sharing = call.name == _shareDocument;
    final shares = sharing ? this.actions.shares : null;
    final card = _CallBox(
      child: _Disclosure(
        minHeight: sharing || !isDesktop ? 44 : 0,
        header: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                SizedBox.square(dimension: 18, child: Center(child: lead)),
                const SizedBox(width: Space.s200),
                Expanded(
                  child: _ToolTitleLine(
                    title: call.title,
                    wrap: sharing,
                    waits: call.status == ToolStatus.waiting,
                  ),
                ),
                Waited(
                  label: status,
                  since: call.workingSince,
                  builder: (text) => _CallStatus(text: text, color: color),
                ),
                _ApprovalMark(
                  approval: approval,
                  denied: call.status == ToolStatus.denied,
                ),
              ],
            ),
            for (final note in notes)
              Padding(
                padding: const EdgeInsets.only(
                  left: 18 + Space.s200,
                  top: Space.s100,
                ),
                child: Text(
                  note,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size100,
                  ),
                ),
              ),
          ],
        ),
        child: Padding(
          padding: const EdgeInsets.only(top: Space.s200),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _MonoPanel(label: "Input", text: _prettyJson(call.input)),
              if (web != null) ...[
                const SizedBox(height: Space.s200),
                _WebResult(result: web),
              ] else if (text.isNotEmpty) ...[
                const SizedBox(height: Space.s200),
                _MonoPanel(
                  label: "Output",
                  text: failureText(call.name, call.status, text),
                ),
              ],
              for (final effect in call.effects) ...[
                const SizedBox(height: Space.s300),
                _EffectLine(
                  what: effect.what,
                  rewinds: !this.actions.incognito,
                ),
                const SizedBox(height: Space.s200),
                _MonoPanel(label: "Details", text: _prettyJson(effect.detail)),
              ],
              if (approval != null) _ApprovalNote(approval: approval),
            ],
          ),
        ),
      ),
    );
    final versions = branches != null && branches.count > 1 ? branches : null;
    final ended =
        call.status == ToolStatus.done || call.status == ToolStatus.failed;
    final memory = memoryTools.contains(call.name) && ended;
    final about = call.name == aboutTool && ended;
    final written = writtenFile(call.name, call.status, call.input);
    // The header's "Browser" opens the same view, so a call offers it only
    // while it works.
    final working =
        call.status == ToolStatus.writing || call.status == ToolStatus.running;
    final watch = call.watch && working;
    if (versions == null &&
        shares == null &&
        !memory &&
        !about &&
        written == null &&
        !watch &&
        files.isEmpty) {
      return card;
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        card,
        if (shares != null && approval != null)
          ValueListenableBuilder(
            valueListenable: approval,
            builder: (context, block, _) {
              if (approvalAnswer(block)?.allow != true) {
                return const SizedBox.shrink();
              }
              final share = shares
                  .where(
                    (s) =>
                        s.source?.chat == this.actions.chat &&
                        s.source?.call == call.node,
                  )
                  .firstOrNull;
              if (share != null) return CopyLink(share);
              return call.status == ToolStatus.done
                  ? const Description("Link unavailable.")
                  : const SizedBox.shrink();
            },
          ),
        for (final file in files)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: FileChip(file: file),
          ),
        if (written != null)
          _CardLink(
            icon: LxIcons.files,
            label: "Open in Files",
            onPressed: () => this.actions.onFile(written),
          ),
        if (memory)
          _CardLink(
            icon: LxIcons.memory,
            label: "What your agent remembers",
            onPressed: this.actions.onMemory,
          ),
        if (about)
          _CardLink(
            icon: LxIcons.person,
            label: "About you",
            onPressed: this.actions.onAbout,
          ),
        if (watch)
          _CardLink(
            icon: LxIcons.visibility,
            label: "Watch",
            onPressed: () => this.actions.onBrowser(control: false),
          ),
        // A turn with no reply has its versions on its last call.
        if (versions != null)
          BranchSwitcher(branches: versions, actions: this.actions),
      ],
    );
  }
}

/// What a card says of `calls`, all failed: "Failed", or the exit status of
/// commands that exited non-zero, if each exited with the same.
String _failedLabel(List<ToolCallBlockContent> calls) {
  final code = calls.first.exitCode;
  final same = code != null && calls.every((call) => call.exitCode == code);
  return same ? "Exit $code" : "Failed";
}

/// A call's status, or a stack's of calls that failed, at the end of its
/// header's line.
class _CallStatus extends StatelessWidget {
  const _CallStatus({required this.text, required this.color});

  final String text;
  final Color color;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(left: Space.s200),
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: this.color,
        fontSize: Fonts.size100,
      ),
    ),
  );
}

/// A call's card, or a stack's header: a box on the chat's background.
class _CallBox extends StatelessWidget {
  const _CallBox({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Space.s300,
          vertical: Space.s200,
        ),
        child: this.child,
      ),
    );
  }
}

/// A link under a call's card, to what the call changed or to its tab, in
/// no color, as it asks nothing of the user.
class _CardLink extends StatelessWidget {
  const _CardLink({
    required this.icon,
    required this.label,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => TextButton.icon(
    onPressed: this.onPressed,
    icon: Icon(this.icon, size: 16),
    label: Text(this.label),
    style: TextButton.styleFrom(
      foregroundColor: LxPalette.of(context).fgSecondary,
      minimumSize: const Size(0, 36),
      visualDensity: VisualDensity.compact,
    ),
  );
}

/// What a call does, on one line: its action, then what it acts on. The
/// action is quieter than a reply's words, so that a run of calls doesn't
/// outweigh the reply. A call that waits is the row to see, so its action
/// stays strong.
class _ToolTitleLine extends StatelessWidget {
  const _ToolTitleLine({
    required this.title,
    required this.waits,
    this.wrap = false,
  });

  final bool wrap;

  final ToolTitle title;

  /// The call waits for the user.
  final bool waits;

  /// The style of a title's detail.
  static TextStyle detailStyle(BuildContext context) =>
      context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size100,
      );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final detail = this.title.detail;
    return Text.rich(
      TextSpan(
        text: this.title.action,
        style: context.fonts.fontUI.copyWith(
          color: this.waits ? p.foreground : p.fgSecondary,
          fontSize: Fonts.size200,
          fontVariations: [
            this.waits
                ? context.fonts.weightSemiBold
                : context.fonts.weightMedium,
          ],
        ),
        children: [
          if (detail != null)
            TextSpan(text: "  $detail", style: detailStyle(context)),
        ],
      ),
      maxLines: this.wrap ? null : 1,
      overflow: this.wrap ? null : TextOverflow.ellipsis,
    );
  }
}

/// A call's denied approval, which folds into the call: "Denied", unless the
/// call's status says so. An allowed call is the common case, so it has no
/// mark.
class _ApprovalMark extends StatelessWidget {
  const _ApprovalMark({required this.approval, required this.denied});

  final ValueListenable<Block>? approval;

  /// The call's status already says it was denied.
  final bool denied;

  @override
  Widget build(BuildContext context) {
    final approval = this.approval;
    if (approval == null) return const SizedBox.shrink();
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: approval,
      builder: (context, block, _) {
        final answer = approvalAnswer(block);
        if (answer == null || answer.allow || this.denied) {
          return const SizedBox.shrink();
        }
        return Padding(
          padding: const EdgeInsets.only(left: Space.s200),
          child: Tooltip(
            message: answer.describe(),
            child: _IconLabel(
              icon: LxIcons.deny,
              label: "Denied",
              iconColor: p.fgTertiary,
            ),
          ),
        );
      },
    );
  }
}

/// How an approval was answered: by which device, if this one, and when.
class ApprovalAnswer {
  const ApprovalAnswer({required this.allow, this.by, this.at});

  final bool allow;

  /// This device's name, if it answered.
  final String? by;

  /// Unix milliseconds.
  final int? at;

  /// e.g. "Allowed on Sam's MacBook at 12:34".
  String describe() {
    final by = this.by;
    final at = this.at;
    return [
      this.allow ? "Allowed" : "Denied",
      if (by != null) "on $by",
      if (at != null) "at ${date_format.formatWhen(at)}",
    ].join(" ");
  }
}

/// The answer of an approval block, if it was answered.
ApprovalAnswer? approvalAnswer(Block block) => switch (block.content) {
  ApprovalBlockContent(state: AnsweredApprovalState(:final allow, :final by)) =>
    ApprovalAnswer(allow: allow, by: by, at: block.at),
  _ => null,
};

/// An answered approval, under the call it folded into: who answered, and
/// when.
class _ApprovalNote extends StatelessWidget {
  const _ApprovalNote({required this.approval});

  final ValueListenable<Block> approval;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.approval,
    builder: (context, block, _) {
      final answer = approvalAnswer(block);
      if (answer == null) return const SizedBox.shrink();
      return Padding(
        padding: const EdgeInsets.only(top: Space.s200),
        child: Text(
          answer.describe(),
          style: context.fonts.fontUI.copyWith(
            color: LxPalette.of(context).fgSecondary,
            fontSize: Fonts.size100,
          ),
        ),
      );
    },
  );
}

/// What a finished web call found, in place of its output: a search's pages,
/// or the page it read. What came from outside is text, and links as a
/// reply's links do.
class _WebResult extends StatelessWidget {
  const _WebResult({required this.result});

  final WebResult result;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = context.fonts.fontUI.copyWith(fontSize: Fonts.size100);
    final strong = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final muted = small.copyWith(color: p.fgSecondary);
    final excerpt = muted.copyWith(
      fontVariations: [context.fonts.weightMedium],
    );
    // What copy copies, and what shows.
    final (text, children) = switch (this.result) {
      FoundPages(:final pages) => (
        [
          for (final page in pages)
            [page.title, page.address.url, ?page.text].join("\n"),
        ].join("\n\n"),
        [
          for (final (i, page) in pages.indexed) ...[
            if (i > 0) const SizedBox(height: Space.s300),
            _link(p, page.title, page.address.link, strong),
            Text(
              page.address.site,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: muted,
            ),
            if (page.text case final text?)
              Text(
                text,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: excerpt,
              ),
          ],
          if (pages.isEmpty) Text("No results", style: muted),
        ],
      ),
      ReadPage(:final title, :final address, :final text, :final lines) => (
        [
          [?title, address.url].join("\n"),
          if (text.isNotEmpty) text,
        ].join("\n\n"),
        [
          if (title != null) Text(title, style: strong),
          _link(p, address.url, address.link, small),
          if (lines != null) Text("Lines $lines", style: muted),
          const SizedBox(height: Space.s200),
          Text(
            text,
            style: Fonts.fontMono.copyWith(
              color: p.foreground,
              fontSize: Fonts.size100,
            ),
          ),
        ],
      ),
    };
    return _MonoPanel(
      label: "Output",
      text: text,
      child: Padding(
        padding: const EdgeInsets.only(right: Space.s300),
        child: MessageSelection(
          actions: const [],
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: children,
          ),
        ),
      ),
    );
  }

  /// `text`, styled as a reply's links are, opening `link` if it has one.
  static Widget _link(LxPalette p, String text, String? link, TextStyle style) {
    if (link == null) return Text(text, style: style);
    return InkWell(
      onTap: () => unawaited(openLink(link)),
      child: Text(
        text,
        style: style.copyWith(
          color: p.link,
          decoration: TextDecoration.underline,
          decorationColor: p.link.withValues(alpha: 0.5),
        ),
      ),
    );
  }
}

/// Monospace text under a small label, selectable, with copy; or `child` in
/// the text's place, which copies as `text`. The text's lines keep their
/// length, as output's columns line up, and a long one scrolls sideways
/// until the user wraps them, which a [BlockView] keeps as [_KeptOpen] does.
class _MonoPanel extends StatelessWidget {
  const _MonoPanel({required this.label, required this.text, this.child});

  final String label;
  final String text;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final child = this.child;
    if (child != null) return this.panel(context, null, child);
    final p = LxPalette.of(context);
    final blockKey = _blockKeyOf(context);
    return WrappableLines(
      storageId: blockKey == null ? null : (_MonoPanel, blockKey, this.label),
      padding: const EdgeInsets.only(right: Space.s300),
      builder: this.panel,
      child: MessageSelection(
        actions: const [],
        child: Text(
          this.text,
          style: Fonts.fontMono.copyWith(
            color: p.foreground,
            fontSize: Fonts.size100,
          ),
        ),
      ),
    );
  }

  /// The panel, with `lines` under its label, and the switch that wraps
  /// them, if it shows.
  Widget panel(BuildContext context, LineWrap? wrap, Widget lines) {
    final p = LxPalette.of(context);
    return Container(
      decoration: BoxDecoration(
        color: p.sunken,
        borderRadius: BorderRadius.circular(LxRadius.r200),
      ),
      padding: const EdgeInsets.fromLTRB(Space.s300, Space.s100, 0, Space.s200),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  this.label,
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size100,
                  ),
                ),
              ),
              if (wrap != null) WrapButton(wrap: wrap, color: p.fgSecondary),
              IconButton(
                tooltip: "Copy",
                visualDensity: VisualDensity.compact,
                iconSize: 14,
                color: p.fgSecondary,
                onPressed: () => copyText(context, this.text, what: this.label),
                icon: const Icon(LxIcons.copy),
              ),
            ],
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 320),
            child: SingleChildScrollView(child: lines),
          ),
        ],
      ),
    );
  }
}

/// A file that a message carries or a tool gave back: its name and size.
class FileChip extends StatelessWidget {
  const FileChip({super.key, required this.file});

  final AttachmentView file;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(LxIcons.file, size: 18, color: p.fgSecondary),
        const SizedBox(width: Space.s200),
        Flexible(
          child: Text(
            this.file.name ?? this.file.mediaType,
            overflow: TextOverflow.ellipsis,
            style: context.fonts.fontUI.copyWith(fontSize: Fonts.size200),
          ),
        ),
        const SizedBox(width: Space.s200),
        Text(
          formatBytes(this.file.size),
          style: context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            fontSize: Fonts.size100,
          ),
        ),
      ],
    );
  }
}

/// `1.2 MB`.
String formatBytes(int bytes) {
  const units = ["B", "KB", "MB", "GB"];
  var size = bytes.toDouble();
  var unit = 0;
  while (size >= 1000 && unit < units.length - 1) {
    size /= 1000;
    unit++;
  }
  final digits = unit == 0 || size >= 10 ? 0 : 1;
  return "${size.toStringAsFixed(digits)} ${units[unit]}";
}

/// The agent asks to run a call, why where the client says, and what the call
/// will do where its tool says: Allow or Deny, and Always allow where the
/// client offers it, then what was answered. An event shows as its calendar
/// entry. A connector's call is titled by its preview's first line, and shows
/// its input at first where it offers no Always allow or its preview doesn't
/// show the whole input.
class ApprovalCard extends StatelessWidget {
  const ApprovalCard({
    super.key,
    required this.approval,
    required this.actions,
  });

  final ApprovalBlockContent approval;
  final BlockActions actions;

  void answer(bool allow) => this.actions.dispatch(
    rs.ApproveIntent(
      chat: this.actions.chat,
      call: this.approval.call,
      allow: allow,
    ),
  );

  void alwaysAllow() => this.actions.dispatch(
    rs.AlwaysAllowIntent(chat: this.actions.chat, call: this.approval.call),
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final state = this.approval.state;
    final asked = state is AskedApprovalState;
    // What the call acts on, unless its preview says so under the question.
    final detail = this.approval.preview == null
        ? this.approval.title.detail
        : null;
    // The preview asks permission. “Sharing” would suggest it had begun.
    final sharing = this.approval.name == _shareDocument;
    final action = switch (this.approval.preview) {
      final preview? when sharing => preview.name,
      _ => this.approval.title.action,
    };
    final named = !this.approval.callsConnector && !sharing;
    final preview = switch (this.approval.preview) {
      final preview?
          when named || preview.rows.isNotEmpty || preview.notes.isNotEmpty =>
        preview,
      _ => null,
    };
    // Whether the card shows an event, as its calendar entry.
    final event = preview != null && preview.subject != PreviewSubject.other;

    final footer = switch (state) {
      AskedApprovalState() => Wrap(
        alignment: WrapAlignment.end,
        spacing: Space.s200,
        runSpacing: Space.s200,
        children: [
          OutlinedButton(
            onPressed: () => this.answer(false),
            style: smallButton(context),
            child: const Text("Deny"),
          ),
          if (this.approval.always && !sharing)
            OutlinedButton(
              onPressed: this.alwaysAllow,
              style: smallButton(context),
              child: const Text("Always allow"),
            ),
          FilledButton(
            onPressed: () => this.answer(true),
            style: smallButton(context),
            child: const Text("Allow"),
          ),
        ],
      ),
      AnsweringApprovalState(:final allow) => _IconLabel(
        icon: LxIcons.pending,
        label: allow ? "Allowing" : "Denying",
        busy: true,
      ),
      // Folded into the tool call by [BlockView].
      AnsweredApprovalState() => const SizedBox.shrink(),
    };

    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(
          color: asked ? p.warning : p.border,
          width: asked ? 1.5 : 1,
        ),
      ),
      padding: const EdgeInsets.all(Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(
                LxIcons.warning,
                size: 18,
                color: asked ? p.warning : p.fgTertiary,
                fill: 1,
              ),
              const SizedBox(width: Space.s200),
              Expanded(
                child: _ApprovalQuestion(
                  action: action,
                  detail: detail,
                  maxLines: sharing ? null : 2,
                ),
              ),
            ],
          ),
          for (final why in [
            if (sharing && this.approval.preview == null)
              "Anyone with the link can read this copy.",
            ?this.approval.why,
          ])
            Padding(
              padding: const EdgeInsets.only(top: Space.s100, left: 26),
              child: Text(
                why,
                style: context.fonts.fontUI.copyWith(
                  color: p.fgSecondary,
                  fontSize: Fonts.size200,
                  height: 1.4,
                ),
              ),
            ),
          // What the call will do, as its tool says, laid out: a section
          // of its own after why, else under the question, whose heading its
          // name goes on with.
          if (preview != null && event)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _EventPreview(preview: preview),
            )
          else if (preview != null)
            Padding(
              padding: EdgeInsets.only(
                top: switch (this.approval.why) {
                  _? => Space.s300,
                  null when named => 0,
                  null => Space.s100,
                },
                left: 26,
              ),
              child: _Preview(
                preview: preview,
                named: named,
                heads: this.approval.why == null,
              ),
            ),
          const SizedBox(height: Space.s200),
          _Disclosure(
            minHeight: sharing ? 44 : 0,
            open: sharing
                ? this.approval.preview == null
                : !named &&
                      (!this.approval.always || !this.approval.showsInput),
            header: Padding(
              // In line with the event's card, or with the question.
              padding: EdgeInsets.only(left: event ? 0 : 26),
              child: Text(
                "Details",
                style: context.fonts.fontUI.copyWith(
                  color: p.fgSecondary,
                  fontSize: Fonts.size100,
                ),
              ),
            ),
            child: Padding(
              padding: const EdgeInsets.only(top: Space.s100),
              child: _MonoPanel(
                label: "Input",
                text: _prettyJson(this.approval.input),
              ),
            ),
          ),
          const SizedBox(height: Space.s200),
          footer,
        ],
      ),
    );
  }
}

/// What an approval asks: whether to allow `action`, and after it, quieter,
/// its `detail`, such as a command. The detail goes on a line of its own where
/// beside the action it would show less than its first word. Each takes up to
/// `maxLines`.
class _ApprovalQuestion extends StatelessWidget {
  const _ApprovalQuestion({
    required this.action,
    required this.detail,
    required this.maxLines,
  });

  final String action;
  final String? detail;
  final int? maxLines;

  /// Whether `question` shows `word`, at `width` wide, whole or for most of a
  /// line.
  bool _shows(
    BuildContext context,
    TextSpan question,
    TextRange word,
    double width,
  ) {
    double shown({int? maxLines}) {
      final painter = TextPainter(
        text: TextSpan(
          style: DefaultTextStyle.of(context).style,
          children: [question],
        ),
        ellipsis: maxLines == null ? null : "…",
        maxLines: maxLines,
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
      )..layout(maxWidth: width);
      final boxes = painter.getBoxesForSelection(
        TextSelection(baseOffset: word.start, extentOffset: word.end),
      );
      painter.dispose();
      return boxes.fold(0, (sum, box) => sum + box.right - box.left);
    }

    return shown(maxLines: this.maxLines) >= min(shown() - 1, width * 0.8);
  }

  @override
  Widget build(BuildContext context) {
    final style = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size250,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final quiet = context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size200,
      fontVariations: [context.fonts.weightNormal],
    );
    Widget text(TextSpan span, TextStyle style) => Text.rich(
      span,
      style: style,
      maxLines: this.maxLines,
      overflow: this.maxLines == null ? null : TextOverflow.ellipsis,
    );
    final action = TextSpan(text: "Allow: ${this.action}");
    final detail = this.detail;
    final first = detail == null ? null : RegExp(r"\S+").firstMatch(detail);
    if (detail == null || first == null) return text(action, style);

    final beside = TextSpan(
      text: "${action.text}  ",
      children: [TextSpan(text: detail, style: quiet)],
    );
    final start = beside.text!.length;
    final word = TextRange(start: start + first.start, end: start + first.end);
    return LayoutBuilder(
      builder: (context, constraints) =>
          this._shows(
            context,
            TextSpan(style: style, children: [beside]),
            word,
            constraints.maxWidth,
          )
          ? text(beside, style)
          : MergeSemantics(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  text(action, style),
                  text(TextSpan(text: detail), quiet),
                ],
              ),
            ),
    );
  }
}

/// What a call will do, as its tool said, as a small record: what it acts
/// on, strong, and when, quieter; a row for each thing it does, its label in
/// a column of its own and a change shown from one side to the other; and
/// each note, apart, in lavender, which stands apart from the card's amber.
class _Preview extends StatelessWidget {
  const _Preview({
    required this.preview,
    required this.named,
    required this.heads,
  });

  final PreviewView preview;

  /// Whether it shows its first line, what the call acts on.
  final bool named;

  /// Whether that line goes on with the question's heading, right above it,
  /// so that its detail, as a subtitle, sits farther from the name than the
  /// name from the question.
  final bool heads;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final body = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final quiet = body.copyWith(color: p.fgSecondary);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s300,
      children: [
        if (this.named)
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: this.heads ? Space.s100 : 0,
            children: [
              Text(
                this.preview.name,
                style: body.copyWith(
                  fontSize: Fonts.size300,
                  fontVariations: [context.fonts.weightSemiBold],
                ),
              ),
              if (this.preview.detail case final detail?)
                Text(detail, style: quiet),
            ],
          ),
        if (this.preview.rows.isNotEmpty) _PreviewRows(rows: this.preview.rows),
        for (final note in this.preview.notes)
          Callout(
            note: note,
            color: p.notice,
            icon: LxIcons.mail,
            alert: false,
          ),
      ],
    );
  }
}

/// A preview's rows: a label in a column of its own, as wide as the widest,
/// and what it is set to, or a change from one side to the other.
class _PreviewRows extends StatelessWidget {
  const _PreviewRows({required this.rows, this.gap = Space.s400, this.line});

  final List<rs.PreviewRow> rows;

  /// Between a label and its value.
  final double gap;

  /// The colour of a line between each two rows, from edge to edge of a
  /// card that they fill; without one, a gap parts them.
  final Color? line;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final body = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final quiet = body.copyWith(color: p.fgSecondary);
    final strong = body.copyWith(fontVariations: [context.fonts.weightMedium]);
    final labelStyle = quiet.copyWith(
      fontVariations: [context.fonts.weightMedium],
    );

    // The labels' column is as wide as the widest, so that they line up.
    final scaler = MediaQuery.textScalerOf(context);
    final measured = DefaultTextStyle.of(context).style.merge(labelStyle);
    double labelWidth(String label) {
      final painter = TextPainter(
        text: TextSpan(text: label, style: measured),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
      )..layout();
      try {
        return painter.width;
      } finally {
        painter.dispose();
      }
    }

    final rows = this.rows;
    final widest = [
      for (final row in rows)
        if (row case FieldPreviewRow(:final label)) labelWidth(label),
    ].fold(0.0, max).ceilToDouble();
    // An icon's box as tall as a line, so that it sits on the first.
    final line = scaler.scale(body.fontSize!) * body.height!;

    // A field, its label `labels` wide, read out as one.
    Widget field(String label, String? from, String to, double labels) {
      final value = switch (from) {
        null => Text(to, style: body),
        // Each side keeps its line if both fit, else the second goes under.
        final String from => Wrap(
          spacing: Space.s200,
          children: [
            Text(from, style: quiet),
            Row(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: 14,
                  height: line,
                  child: Icon(
                    LxIcons.arrowRight,
                    size: 14,
                    color: p.fgSecondary,
                  ),
                ),
                const SizedBox(width: Space.s100),
                Flexible(child: Text(to, style: strong)),
              ],
            ),
          ],
        ),
      };
      return Semantics(
        container: true,
        excludeSemantics: true,
        label: from == null ? "$label: $to" : "$label: from $from to $to",
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: labels,
              child: Text(label, style: labelStyle),
            ),
            SizedBox(width: this.gap),
            Expanded(child: value),
          ],
        ),
      );
    }

    return LayoutBuilder(
      builder: (context, constraints) {
        // Up to a share of the width, past which a label wraps.
        final labels = min(widest, constraints.maxWidth * 0.4);
        final shown = [
          for (final row in rows)
            switch (row) {
              FieldPreviewRow(:final label, :final from, :final to) => field(
                label,
                from,
                to,
                labels,
              ),
              TextPreviewRow(:final text) => Text(text, style: body),
            },
        ];
        final line = this.line;
        if (line == null) {
          // A gap between rows, so that a wrapped row doesn't read as two.
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s200,
            children: shown,
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (nth, row) in shown.indexed) ...[
              if (nth > 0) Divider(height: 1, thickness: 1, color: line),
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: Space.s300,
                  vertical: Space.s200,
                ),
                child: row,
              ),
            ],
          ],
        );
      },
    );
  }
}

/// What a call will do to an event: the event as its calendar entry, in a
/// card of its own, with its rows if it is new; else what the call does to
/// it, in a second card; then each note.
class _EventPreview extends StatelessWidget {
  const _EventPreview({required this.preview});

  final PreviewView preview;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final body = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final quiet = body.copyWith(color: p.fgSecondary);
    final title = body.copyWith(
      fontSize: Fonts.size300,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final PreviewView(:subject, :name, :detail, :rows) = this.preview;
    final adds = subject == PreviewSubject.addedEvent;
    // Seen on the approval's ground and on the cards', in either theme.
    final line = p.fgTertiary.withValues(alpha: 0.4);

    Widget card(Widget child) => Container(
      decoration: BoxDecoration(
        color: p.sunken,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: line),
      ),
      child: child,
    );

    final event = Padding(
      padding: const EdgeInsets.all(Space.s300),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // As tall as the name's line, which it stands beside.
          SizedBox(
            height: MediaQuery.textScalerOf(
              context,
            ).scale(title.fontSize! * title.height!),
            child: Icon(LxIcons.calendar, size: 18, color: p.fgSecondary),
          ),
          const SizedBox(width: Space.s200),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(name, style: title),
                if (detail != null)
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Text(detail, style: quiet),
                  ),
                if (adds && rows.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: Space.s300),
                    child: _PreviewRows(rows: rows, gap: Space.s300),
                  ),
              ],
            ),
          ),
        ],
      ),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s400,
      children: [
        card(event),
        if (!adds && rows.isNotEmpty)
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s100,
            children: [
              if (subject == PreviewSubject.changedEvent)
                Padding(
                  // In line with the labels, past the card's border.
                  padding: const EdgeInsets.only(left: Space.s300 + 1),
                  child: Text(
                    "Changes",
                    style: quiet.copyWith(
                      fontSize: Fonts.size100,
                      fontVariations: [context.fonts.weightMedium],
                    ),
                  ),
                ),
              card(_PreviewRows(rows: rows, gap: Space.s300, line: line)),
            ],
          ),
        for (final note in this.preview.notes)
          Callout(
            note: note,
            color: p.notice,
            icon: LxIcons.mail,
            alert: false,
          ),
      ],
    );
  }
}

/// The agent's offer to connect the user's mail or calendar, in place of its
/// call: why, in the agent's words, and what it adds to an account connected
/// already; a button per provider the home connects at, whose step before the
/// sign-in starts the home's flow, or that flow, and "Not now". An offer that
/// names a provider shows that one's button alone. Once the offer is
/// answered, a quiet line.
class OfferCard extends StatelessWidget {
  const OfferCard({
    super.key,
    required this.offer,
    required this.current,
    required this.home,
    required this.settings,
    required this.actions,
  });

  final OfferBlockContent offer;
  final ValueGetter<bool> current;

  /// The home whose `connect` it shows, if the client knows it.
  final HomeView? home;

  /// The account's settings, once they come.
  final rs.SettingsView? settings;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) {
    final offer = this.offer;
    final (providers, _) = providersOf(this.home);
    return _OfferFrame(
      key: this.actions.offerKey(offer.home, offer.call),
      current: this.current,
      call: offer.call,
      home: offer.home,
      view: this.home,
      state: offer.state,
      icon: switch (offer.grant) {
        Grant.mail => LxIcons.mail,
        Grant.calendar => LxIcons.calendar,
        Grant.files => LxIcons.folder,
      },
      title: offerTitle(offer.grant),
      reasons: [offer.why, offer.adds].nonNulls.toList(),
      does: offerLine(offer.grant, this.settings),
      settings: this.settings,
      actions: this.actions,
      buttons: (open) => [
        for (final ConnectableProvider(:provider, :grants)
            in providers ?? const [])
          if (grants.contains(offer.grant) &&
              (offer.provider == null || offer.provider == provider))
            FilledButton(
              onPressed: () =>
                  open(ProviderStep(provider: provider, grants: [offer.grant])),
              style: smallButton(context),
              child: Text(continueWith(provider)),
            ),
      ],
    );
  }
}

/// The agent's offer to connect a service to the chat's home, or to sign in
/// to a connector again, in place of its call: why, in the agent's words,
/// and what the agent reaches through it; "Not now", and Continue, whose
/// step before the sign-in starts the home's flow; then how the offer
/// ended.
class ConnectorOfferCard extends StatelessWidget {
  const ConnectorOfferCard({
    super.key,
    required this.offer,
    required this.current,
    required this.home,
    required this.settings,
    required this.actions,
  });

  final ConnectorOfferBlockContent offer;
  final ValueGetter<bool> current;

  /// The home whose `connect` it shows, if the client knows it.
  final HomeView? home;
  final rs.SettingsView? settings;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) {
    final offer = this.offer;
    final step = offerStep(offer);
    final unavailable = this.home?.connect.can is UnavailableConnectableView;
    return _OfferFrame(
      key: this.actions.offerKey(offer.home, offer.call),
      current: this.current,
      call: offer.call,
      home: offer.home,
      view: this.home,
      state: offer.state,
      icon: LxIcons.plug,
      title: connectTitle(offer.name, offer.target),
      reasons: [?offer.why],
      does: serviceDoes(step, this.home, this.settings),
      settings: this.settings,
      actions: this.actions,
      buttons: (open) => [
        if (!unavailable)
          FilledButton(
            onPressed: () => open(step),
            style: smallButton(context),
            child: const Text("Continue"),
          ),
      ],
    );
  }
}

/// The card of the agent's offer, by call `call`, to connect something to
/// `home`: its `icon` and `title`, the agent's `reasons` and what
/// connecting `does`, once known; "Not now" and the `buttons` that open a
/// step before the sign-in, in their place, which starts the home's flow, or
/// that flow; then how `state` says it ended, a quiet line.
class _OfferFrame extends StatefulWidget {
  const _OfferFrame({
    required super.key,
    required this.current,
    required this.call,
    required this.home,
    required this.view,
    required this.state,
    required this.icon,
    required this.title,
    required this.reasons,
    required this.does,
    required this.settings,
    required this.actions,
    required this.buttons,
  });

  final ValueGetter<bool> current;
  final String call;
  final String home;

  /// The home as the client shows it, if it knows the home.
  final HomeView? view;
  final rs.OfferState state;
  final IconData icon;
  final String title;
  final List<String> reasons;
  final String? does;

  /// As [ConnectSteps.settings].
  final rs.SettingsView? settings;
  final BlockActions actions;

  /// The buttons that each open their step, by `open`.
  final List<Widget> Function(ValueChanged<ConnectStep> open) buttons;

  @override
  State<_OfferFrame> createState() => _OfferFrameState();
}

class _OfferFrameState extends State<_OfferFrame> {
  /// The step before the sign-in, in the buttons' place, while it shows.
  ConnectStep? step;

  /// Shows `step`, unless the card went since, as before a refusal. A step
  /// that opens takes away how the home's last flow ended.
  void show(ConnectStep? step) {
    if (!this.mounted || !this.widget.current()) return;
    final widget = this.widget;
    if (step != null && saysEnded(widget.view?.connect.flow)) {
      widget.actions.dispatch(rs.DismissConnectionIntent(home: widget.home));
    }
    this.setState(() => this.step = step);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    Widget quiet(String label) => _IconLabel(
      icon: this.widget.icon,
      label: label,
      iconColor: p.fgTertiary,
    );
    return switch (this.widget.state) {
      WaitingOfferState() => this.waiting(context),
      ConnectedOfferState(:final address) => quiet("Connected $address"),
      DeclinedOfferState() => quiet("Not now"),
      MovedOnOfferState() => quiet("Skipped"),
    };
  }

  Widget waiting(BuildContext context) {
    final p = LxPalette.of(context);
    final widget = this.widget;
    final dispatch = widget.actions.dispatch;
    final store = widget.actions.connections;
    final flow = widget.view?.connect.flow;
    final (_, why) = providersOf(widget.view);
    final secondary = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final buttons = [
      OutlinedButton(
        onPressed: () {
          if (!this.mounted || !widget.current()) return;
          dispatch(
            rs.ApproveIntent(
              chat: widget.actions.chat,
              call: widget.call,
              allow: false,
            ),
          );
        },
        style: smallButton(context),
        child: const Text("Not now"),
      ),
      if (store?.connectionKey(widget.home) != null)
        ...widget.buttons(this.show),
    ];
    final step = this.step;
    final does = widget.does;

    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      padding: const EdgeInsets.all(Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(widget.icon, size: 18, color: p.fgSecondary),
              const SizedBox(width: Space.s200),
              Expanded(
                child: Text(
                  widget.title,
                  style: context.fonts.fontUI.copyWith(
                    fontSize: Fonts.size250,
                    fontVariations: [context.fonts.weightSemiBold],
                  ),
                ),
              ),
            ],
          ),
          for (final reason in widget.reasons)
            Padding(
              padding: const EdgeInsets.only(top: Space.s100, left: 26),
              child: Text(reason, style: secondary),
            ),
          // The step repeats it.
          if (step == null && does != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s100, left: 26),
              child: Text(does, style: secondary),
            ),
          if (flow != null && store != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300, left: 26),
              child: ConnectFlowStatus(
                current: widget.current,
                home: widget.home,
                flow: flow,
                store: store,
              ),
            ),
          if (startsAgain(flow)) ...[
            if (why != null)
              Padding(
                padding: const EdgeInsets.only(top: Space.s300, left: 26),
                child: Text(why, style: secondary),
              ),
            if (step != null && store != null)
              Padding(
                padding: const EdgeInsets.only(top: Space.s300, left: 26),
                child: ConnectSteps(
                  current: widget.current,
                  home: widget.home,
                  view: widget.view,
                  settings: widget.settings,
                  step: step,
                  show: this.show,
                  store: store,
                  reveal: true,
                ),
              )
            else
              Padding(
                padding: const EdgeInsets.only(top: Space.s300),
                child: Wrap(
                  alignment: WrapAlignment.end,
                  spacing: Space.s200,
                  runSpacing: Space.s200,
                  children: buttons,
                ),
              ),
          ],
        ],
      ),
    );
  }
}

/// The agent asks the user to share a folder of the computer, in place of
/// its call: the folder, the agent's reason, and the command that shares it
/// there, with Copy; then "I've shared it" and "Not now", which share
/// nothing. Once the request is answered, a quiet line.
class FolderRequestCard extends StatelessWidget {
  const FolderRequestCard({
    super.key,
    required this.request,
    required this.actions,
  });

  final FolderRequestBlockContent request;
  final BlockActions actions;

  void answer(bool allow) => this.actions.dispatch(
    rs.ApproveIntent(
      chat: this.actions.chat,
      call: this.request.call,
      allow: allow,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    Widget quiet(String label) =>
        _IconLabel(icon: LxIcons.folder, label: label, iconColor: p.fgTertiary);
    return switch (this.request.state) {
      AskedFolderRequestState() ||
      AnsweringFolderRequestState() => this.asked(context),
      SharedFolderRequestState() => quiet("Shared ${this.request.path}"),
      NotSharedFolderRequestState() => quiet("Not shared yet"),
      NotNowFolderRequestState() => quiet("Not now"),
    };
  }

  Widget asked(BuildContext context) {
    final p = LxPalette.of(context);
    final request = this.request;
    final access = request.change ? "read and change" : "read";
    final secondary = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final footer = switch (request.state) {
      AnsweringFolderRequestState(:final allow) => _IconLabel(
        icon: LxIcons.pending,
        label: allow ? "Checking" : "Sending",
        busy: true,
      ),
      _ => Row(
        mainAxisAlignment: MainAxisAlignment.end,
        children: [
          OutlinedButton(
            onPressed: () => this.answer(false),
            style: smallButton(context),
            child: const Text("Not now"),
          ),
          const SizedBox(width: Space.s200),
          FilledButton(
            onPressed: () => this.answer(true),
            style: smallButton(context),
            child: const Text("I've shared the folder"),
          ),
        ],
      ),
    };

    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      padding: const EdgeInsets.all(Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(LxIcons.folder, size: 18, color: p.fgSecondary),
              const SizedBox(width: Space.s200),
              Expanded(
                child: Text(
                  "Share ${request.path} for the agent to $access?",
                  style: context.fonts.fontUI.copyWith(
                    fontSize: Fonts.size250,
                    fontVariations: [context.fonts.weightSemiBold],
                  ),
                ),
              ),
            ],
          ),
          if (request.why case final why?)
            Padding(
              padding: const EdgeInsets.only(top: Space.s100, left: 26),
              child: Text("The agent says: “$why”", style: secondary),
            ),
          if (request.warning case final warning?)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200, left: 26),
              child: _IconLabel(
                icon: LxIcons.key,
                label: warning,
                color: p.warning,
              ),
            ),
          Padding(
            padding: const EdgeInsets.only(top: Space.s200, left: 26),
            child: Text("On ${request.computer}, run:", style: secondary),
          ),
          Padding(
            padding: const EdgeInsets.only(top: Space.s100, left: 26),
            child: Container(
              decoration: BoxDecoration(
                color: p.sunken,
                borderRadius: BorderRadius.circular(LxRadius.r200),
              ),
              padding: const EdgeInsets.only(left: Space.s300),
              child: Row(
                children: [
                  Expanded(
                    // A selectable text would check the clipboard, which
                    // the card never reads.
                    child: Text(
                      request.command,
                      style: Fonts.fontMono.copyWith(
                        color: p.foreground,
                        fontSize: Fonts.size100,
                      ),
                    ),
                  ),
                  IconButton(
                    tooltip: "Copy",
                    visualDensity: VisualDensity.compact,
                    iconSize: 14,
                    color: p.fgSecondary,
                    onPressed: () =>
                        copyText(context, request.command, what: "Command"),
                    icon: const Icon(LxIcons.copy),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: Space.s300),
          footer,
        ],
      ),
    );
  }
}

/// The agent asks the user to choose: the question, and a button per option,
/// which sends the option's text as the user's message. Once a message
/// follows, its option, if it is one, stays marked.
class QuestionCard extends StatelessWidget {
  const QuestionCard({
    super.key,
    required this.question,
    required this.actions,
  });

  final QuestionBlockContent question;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) => _AskCard(
    ask: this.question.question,
    options: this.question.options,
    state: this.question.state,
    actions: this.actions,
  );
}

/// The agent hands the user its browser for a task: a question's card of the
/// task and its answers, with "Open the browser", which opens the live view
/// in control, until it is answered.
class HandOverCard extends StatelessWidget {
  const HandOverCard({
    super.key,
    required this.handOver,
    required this.actions,
  });

  final HandOverBlockContent handOver;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) => _AskCard(
    ask: this.handOver.task,
    options: this.handOver.answers,
    state: this.handOver.state,
    actions: this.actions,
    action: switch (this.handOver.state) {
      AnsweredQuestionState() => null,
      WaitingQuestionState() => FilledButton.icon(
        onPressed: () => this.actions.onBrowser(control: true),
        style: smallButton(context),
        icon: const Icon(LxIcons.pointer, size: 16),
        label: const Text("Open the browser"),
      ),
    },
  );
}

/// The card of `ask`: `action`, if any, and, under "Reply with:", a button per
/// option, which sends the option's text as the user's message. Once a message
/// follows, its option, if it is one, stays marked.
class _AskCard extends StatefulWidget {
  const _AskCard({
    required this.ask,
    required this.options,
    required this.state,
    required this.actions,
    this.action,
  });

  final String ask;
  final List<String> options;
  final QuestionState state;
  final BlockActions actions;
  final Widget? action;

  @override
  State<_AskCard> createState() => _AskCardState();
}

class _AskCardState extends State<_AskCard> {
  /// Set by a tap, so that the buttons die before the send shows.
  bool sent = false;

  void pick(String option) {
    if (this.sent || this.widget.actions.held) return;
    // An incognito chat's message can be refused, and the option tried again.
    if (!this.widget.actions.incognito) this.setState(() => this.sent = true);
    this.widget.actions.send(option);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final ask = this.widget;
    final picked = switch (ask.state) {
      AnsweredQuestionState(:final picked) => picked,
      WaitingQuestionState() => null,
    };
    final answered = ask.state is AnsweredQuestionState;
    final live =
        !answered && !ask.actions.running && !ask.actions.held && !this.sent;
    // An option of up to 80 characters wraps rather than overflows.
    final style = smallButton(context).copyWith(
      alignment: AlignmentDirectional.centerStart,
      padding: const WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: Space.s400, vertical: Space.s200),
      ),
    );
    final marked = style.copyWith(
      foregroundColor: WidgetStatePropertyAll(p.foreground),
      side: WidgetStatePropertyAll(BorderSide(color: p.foreground, width: 1.5)),
    );
    Widget option(int index, String text) => MergeSemantics(
      child: Semantics(
        selected: answered ? index == picked : null,
        child: OutlinedButton(
          onPressed: live ? () => this.pick(text) : null,
          style: index == picked ? marked : style,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (index == picked) ...[
                const Icon(LxIcons.approve, size: 16),
                const SizedBox(width: Space.s200),
              ],
              Flexible(child: Text(text)),
            ],
          ),
        ),
      ),
    );

    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      padding: const EdgeInsets.all(Space.s300),
      // The options' group, labelled by the question.
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        label: ask.ask,
        child: Column(
          crossAxisAlignment: isDesktop
              ? CrossAxisAlignment.start
              : CrossAxisAlignment.stretch,
          children: [
            ExcludeSemantics(
              child: Text(
                ask.ask,
                style: context.fonts.fontUI.copyWith(
                  fontSize: Fonts.size250,
                  fontVariations: [context.fonts.weightMedium],
                  height: 1.4,
                ),
              ),
            ),
            if (ask.action case final action?)
              Padding(
                padding: const EdgeInsets.only(top: Space.s300),
                child: action,
              ),
            if (!answered)
              Padding(
                padding: const EdgeInsets.only(top: Space.s300),
                child: Text(
                  "Reply with:",
                  style: context.fonts.fontUI.copyWith(
                    fontSize: Fonts.size200,
                    color: p.fgSecondary,
                  ),
                ),
              ),
            for (final (index, text) in ask.options.indexed)
              Padding(
                padding: const EdgeInsets.only(top: Space.s200),
                child: option(index, text),
              ),
          ],
        ),
      ),
    );
  }
}

/// Something the agent did that a rewind doesn't take back.
class _Effect extends StatelessWidget {
  const _Effect({required this.effect, required this.rewinds});

  final EffectBlockContent effect;

  /// As [_EffectLine.rewinds] says.
  final bool rewinds;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      padding: const EdgeInsets.symmetric(
        horizontal: Space.s300,
        vertical: Space.s200,
      ),
      child: _Disclosure(
        header: _EffectLine(what: this.effect.what, rewinds: this.rewinds),
        child: Padding(
          padding: const EdgeInsets.only(top: Space.s200),
          child: _MonoPanel(
            label: "Details",
            text: _prettyJson(this.effect.detail),
          ),
        ),
      ),
    );
  }
}

/// What the agent did that can't be taken back, and that going back won't
/// undo it, where the chat can go back.
class _EffectLine extends StatelessWidget {
  const _EffectLine({required this.what, required this.rewinds});

  final String what;

  /// Whether the chat can go back to before a message.
  final bool rewinds;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        // Quiet, like a call's kind, as it asks nothing of the user.
        SizedBox.square(
          dimension: 18,
          child: Center(
            child: Icon(LxIcons.effect, size: 16, color: p.fgTertiary),
          ),
        ),
        const SizedBox(width: Space.s200),
        Flexible(
          child: Text.rich(
            TextSpan(
              text: this.what,
              children: [
                if (this.rewinds)
                  TextSpan(
                    text: "  Going back won't undo this action",
                    style: context.fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      fontSize: Fonts.size100,
                      fontVariations: const [],
                    ),
                  ),
              ],
            ),
            // As quiet as a call's action.
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              fontVariations: [context.fonts.weightMedium],
            ),
          ),
        ),
      ],
    );
  }
}

/// Compaction: what stands for the messages before it.
class _Summary extends StatelessWidget {
  const _Summary({required this.summary, required this.actions});

  final SummaryBlockContent summary;
  final BlockActions actions;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return _Disclosure(
      header: Row(
        children: [
          Expanded(child: Divider(color: p.border)),
          const SizedBox(width: Space.s300),
          _IconLabel(
            icon: LxIcons.summary,
            label: "Earlier messages, summarized",
            iconColor: p.fgTertiary,
          ),
          const SizedBox(width: Space.s300),
          Expanded(child: Divider(color: p.border)),
        ],
      ),
      child: Padding(
        padding: const EdgeInsets.only(top: Space.s300),
        child: MessageSelection(
          actions: const [],
          child: Markdown(
            blocks: this.summary.markdown,
            color: p.fgSecondary,
            breaks: true,
            blockKey: _blockKeyOf(context),
            onFile: this.actions.onFile,
          ),
        ),
      ),
    );
  }
}

/// A turn's end's notice, when the turn ended but showed nothing.
const String noAnswer = "No answer came back.";

/// The note under a turn whose last response stopped at the model's limit.
const String cutOff =
    "The model reached its reply limit before it finished. "
    "Its thinking counts toward that limit.";

/// A turn that ended early: stopped; failed, or done with nothing to show,
/// with the way to run it again; out of credit, with the way to the credit
/// page; or stopped at its bound or cut off at the model's limit, with the
/// way on. One cut off shows what its request cost if nothing else does.
class _TurnEnd extends StatelessWidget {
  const _TurnEnd({
    required this.outcome,
    this.request,
    required this.onCredits,
    this.onContinue,
    this.awaitsNext = false,
    this.onTryAgain,
  });

  final TurnOutcome outcome;

  /// The message that starts the request, as [BlockView] says.
  final ValueListenable<Block>? request;

  final VoidCallback onCredits;

  /// Goes on from a turn stopped at its bound or cut off, while the turn ends
  /// the chat.
  final VoidCallback? onContinue;

  /// Whether the chat goes on from the turn, but shows nothing after it yet.
  final bool awaitsNext;

  /// Runs a failed turn, or one with no answer, again from its message,
  /// while the turn ends the chat.
  final ValueChanged<BuildContext>? onTryAgain;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return switch (this.outcome) {
      StoppedTurnOutcome() => Center(
        child: _IconLabel(
          icon: LxIcons.stop,
          label: "Stopped",
          iconColor: p.fgTertiary,
        ),
      ),
      StepsTurnOutcome(:final steps) => Center(
        child: Wrap(
          alignment: WrapAlignment.center,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: Space.s300,
          runSpacing: Space.s200,
          children: [
            _IconLabel(
              icon: LxIcons.stop,
              label: "Stopped after $steps steps.",
              iconColor: p.fgTertiary,
            ),
            if (this.onContinue case final onContinue?)
              _ContinueButton(onPressed: onContinue),
          ],
        ),
      ),
      CutTurnOutcome() => Center(
        child: _RequestCost(
          request: this.request,
          // The button is always under the note, never beside it, so that the
          // note stays where it is as the button goes.
          builder: (figure, split) => Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              _IconLabel(
                icon: LxIcons.stop,
                label: cutOff,
                iconColor: p.fgTertiary,
                wraps: true,
              ),
              // Under the note's words, not its icon.
              if (figure != null)
                Padding(
                  padding: const EdgeInsets.only(
                    top: Space.s100,
                    left: _IconLabel.labelIndent,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [figure, ?split],
                  ),
                ),
              if (this.onContinue != null || this.awaitsNext)
                Padding(
                  padding: const EdgeInsets.only(left: _IconLabel.labelIndent),
                  child: _ThoughtRoom(
                    child: switch (this.onContinue) {
                      final onContinue? => _ContinueButton(
                        onPressed: onContinue,
                      ),
                      null => null,
                    },
                  ),
                ),
            ],
          ),
        ),
      ),
      FailedTurnOutcome(:final message) => this.failure(context, message),
      NoAnswerTurnOutcome() => this.failure(context, noAnswer),
      NoCreditTurnOutcome(:final message) => CreditCallout(
        message: message,
        onCredits: this.onCredits,
      ),
    };
  }

  /// A failure's notice, saying `message`, with "Try again".
  Widget failure(BuildContext context, String message) {
    final line = MessageSelection(actions: const [], child: ErrorLine(message));
    final onTryAgain = this.onTryAgain;
    return ErrorCallout(
      child: onTryAgain == null
          ? line
          : ErrorWithButton(
              message: message,
              line: line,
              label: "Try again",
              button: (label) => OutlinedButton(
                onPressed: () => onTryAgain(context),
                style: _calloutButton(),
                child: label,
              ),
            ),
    );
  }
}

/// Room as tall as the row of a closed thought, with `child` in it, if any.
///
/// The chat's list grows from its bottom, so what is above moves unless the
/// thought that comes next takes just the room that Continue leaves.
class _ThoughtRoom extends StatelessWidget {
  const _ThoughtRoom({this.child});

  final Widget? child;

  @override
  Widget build(BuildContext context) => Stack(
    alignment: Alignment.centerLeft,
    children: [
      // Built as the thought's row is, so that it is as tall in any text size.
      // Its label is a space, as a line of no text can be a pixel taller.
      Visibility(
        visible: false,
        maintainState: true,
        maintainAnimation: true,
        maintainSize: true,
        child: Padding(
          padding: _rowPadding + _Disclosure.headerPadding,
          child: const _IconLabel(icon: LxIcons.reasoning, label: " "),
        ),
      ),
      ?this.child,
    ],
  );
}

/// The Continue of a turn stopped at its bound or cut off, which goes dead once
/// pressed, so that a second press, before the send takes the note off the
/// chat's end, sends nothing.
class _ContinueButton extends StatefulWidget {
  const _ContinueButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  State<_ContinueButton> createState() => _ContinueButtonState();
}

class _ContinueButtonState extends State<_ContinueButton> {
  bool pressed = false;

  void press() {
    if (this.pressed) return;
    this.setState(() => this.pressed = true);
    this.widget.onPressed();
  }

  @override
  Widget build(BuildContext context) => OutlinedButton(
    onPressed: this.pressed ? null : this.press,
    style: smallOutlined(context),
    child: const Text("Continue"),
  );
}

/// Why nothing runs for want of credit, in the core's words, with the way
/// to the credit page.
class CreditCallout extends StatelessWidget {
  const CreditCallout({
    super.key,
    required this.message,
    required this.onCredits,
  });

  final String message;
  final VoidCallback onCredits;

  @override
  Widget build(BuildContext context) => ErrorCallout(
    child: ErrorWithButton(
      message: this.message,
      label: "See your credit",
      button: (label) => OutlinedButton(
        onPressed: this.onCredits,
        style: _calloutButton(),
        child: label,
      ),
    ),
  );
}

/// A button's style in an error's box: compact, beside its line or under it.
ButtonStyle _calloutButton() => OutlinedButton.styleFrom(
  minimumSize: const Size(0, 32),
  visualDensity: VisualDensity.compact,
);

/// An error's box, tinted in the error color.
class ErrorCallout extends StatelessWidget {
  const ErrorCallout({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      decoration: BoxDecoration(
        color: p.error.withValues(alpha: 0.08),
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.error.withValues(alpha: 0.4)),
      ),
      padding: const EdgeInsets.all(Space.s300),
      child: this.child,
    );
  }
}
