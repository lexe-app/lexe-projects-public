// The open chat's blocks as a scrolling list, newest at the bottom.

import 'dart:collection' show SplayTreeMap;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show Block, ToolCallBlockContent;
import 'package:flutter/foundation.dart' show ValueListenable, listEquals;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:lexe_bot/store.dart' show BlockJump, BlockList;
import 'package:lexe_bot/style.dart' show LxColors, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/blocks.dart'
    show
        BlockActions,
        BlockRow,
        BlockView,
        DisclosureToggled,
        ListRow,
        StackView,
        StepsRow,
        StepsView,
        foldRepeats,
        foldSteps,
        openRow,
        replyCosts;

/// The open chat's blocks. While the user is at the bottom, the list follows
/// the last block as it streams; once they scroll up, it holds still.
///
/// The list is reversed, so it opens at the bottom of a long chat without
/// estimating its height, and a growing last block grows upward. A block that
/// grows or arrives below the user's view would then push what they read up
/// the screen, so the list's physics move the scroll offset by as much, in
/// the same frame.
///
/// They do so too for a view scrolled up as the on-screen keyboard opens or
/// closes, which moves the view's bottom edge: the chat stays where it is on
/// the screen, and the keyboard covers its end, or uncovers it. A view at the
/// bottom moves with that edge instead, as it follows the last block, and so
/// does a scrolled-up view once the closing keyboard has brought it there.
///
/// It can also go to a block, as a search hit opens its message, or a switch
/// of versions shows the message they hang from: see
/// [BlockListViewState.goTo].
///
/// Three or more calls in a row that did the same thing show as one row, a
/// [StackView], and so do the thoughts between them. A turn's calls and
/// thoughts show as one row too, a [StepsView], above its reply or its end,
/// all but the newest while it runs.
class BlockListView extends StatefulWidget {
  const BlockListView({
    super.key,
    required this.blocks,
    required this.actions,
    this.editing,
    this.jump,
    this.head,
  });

  final BlockList blocks;
  final BlockActions actions;

  /// Above the first block, such as the chat's verified line.
  final Widget? head;

  /// The key of the user message being edited, if any.
  final String? editing;

  /// A block to go to once the list shows its chat, which the list takes,
  /// setting it back to null. A key no block of the chat has is dropped.
  final ValueNotifier<BlockJump?>? jump;

  @override
  State<BlockListView> createState() => BlockListViewState();
}

class BlockListViewState extends State<BlockListView>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  final ScrollController controller = ScrollController();
  final ScrollAnchor anchor = ScrollAnchor();
  final ValueNotifier<bool> scrolledUp = ValueNotifier(false);

  /// How much of the screen's bottom the keyboard took when the list last
  /// looked, in physical pixels.
  double keyboard = 0.0;

  /// The rows, which change with the blocks and the run.
  late _Rows _rows = _Rows(
    this.widget.blocks,
    running: this.widget.actions.running,
  );

  /// What the open chat's blocks keep by key, such as which the user opened.
  PageStorageBucket storage = PageStorageBucket();

  /// Each row's index in the reversed list, by its key, for the keys of
  /// [indexedKeys].
  Map<String, int> indexes = const {};
  List<String> indexedKeys = const [];

  /// Whether the list shows nothing and takes no input, which it does only
  /// while a jump waits for its chat or looks for its block.
  bool hidden = false;

  /// Whether a jump waits for the frame to end.
  bool jumpWaits = false;

  /// Whether an anchor pick waits for the scrolled-to rows to be laid out.
  bool _anchorPickWaits = false;

  /// The jump under way, if any.
  _Jump? _jump;

  /// The block last gone to, and its mark's strength, from 1 to 0.
  String? marked;
  late final AnimationController mark;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    this.mark = AnimationController(
      vsync: this,
      duration: const Duration(seconds: 2),
    );
    this.widget.jump?.addListener(this.onJump);
    this.hidden = this.jumpsHere;
    this.onJump();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The keyboard may be open already.
    this.lookAtKeyboard();
  }

  @override
  void didChangeMetrics() => this.lookAtKeyboard();

  @override
  void didUpdateWidget(BlockListView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.blocks != this.widget.blocks) {
      this._rows.dispose();
      this._rows = _Rows(
        this.widget.blocks,
        running: this.widget.actions.running,
      );
    }
    this._rows.running = this.widget.actions.running;
    if (oldWidget.jump != this.widget.jump) {
      oldWidget.jump?.removeListener(this.onJump);
      this.widget.jump?.addListener(this.onJump);
    }
    if (oldWidget.actions.chat != this.widget.actions.chat) {
      this.storage = PageStorageBucket();
      this._jump = null;
      this.hidden = this.jumpsHere;
      this.toBottom();
      this.onJump();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    this.widget.jump?.removeListener(this.onJump);
    this._rows.dispose();
    this.controller.dispose();
    this.scrolledUp.dispose();
    this.mark.dispose();
    super.dispose();
  }

  /// If the keyboard moved, has the list's next layout, in this frame, hold a
  /// scrolled-up chat still on the screen, also under another page, where the
  /// list is still laid out. It reads the view itself, as a [Scaffold] hides
  /// from its body the keyboard it made room for.
  void lookAtKeyboard() {
    final keyboard = View.of(this.context).viewInsets.bottom;
    if (keyboard == this.keyboard) return;
    this.keyboard = keyboard;
    this.anchor.keyboardMoved = true;
    _afterFrame(() {
      this.anchor.keyboardMoved = false;
      if (!this.mounted || !this.controller.hasClients) return;
      final pixels = this.controller.position.pixels;
      this.showScrolledUp(pixels);
      if (!this.anchor.holds) this.anchor.pick(pixels);
    });
  }

  /// Whether a jump waits for this list's chat.
  bool get jumpsHere =>
      this.widget.jump?.value?.chat == this.widget.actions.chat;

  /// Whether the list is hidden with no jump under way, as for a jump that
  /// waits for its chat, or did.
  bool get hiddenToWait => this.hidden && this._jump == null;

  /// Takes a jump into this list's chat once the frame has laid it out, or
  /// shows the list if it hid for a jump that no longer waits.
  void onJump() {
    if (this.jumpWaits || !(this.jumpsHere || this.hiddenToWait)) return;
    this.jumpWaits = true;
    _afterFrame(this.takeJump);
  }

  /// Calls `then` after the next frame, which it asks for.
  static void _afterFrame(VoidCallback then) {
    SchedulerBinding.instance
      ..addPostFrameCallback((_) => then())
      ..ensureVisualUpdate();
  }

  void takeJump() {
    this.jumpWaits = false;
    if (!this.mounted) return;
    // A page on its way out, as a phone's chat is as it goes back, leaves
    // the jump to the page that opens the chat.
    final active = ModalRoute.isActiveOf(this.context) ?? true;
    if (active && this.jumpsHere) {
      // A chat's blocks all come at once, but may come a frame after the
      // chat: until then, the jump waits, and the list stays hidden. If they
      // never come, the jump stays pending, and the list hidden and empty.
      if (this.indexes.isEmpty) return;
      final jump = this.widget.jump!;
      final (:key, :mark, chat: _) = jump.value!;
      jump.value = null;
      // A block in a stack or a turn's steps is gone to in its row, which
      // opens, as does a stack in the steps.
      final row = this._rows.rowOf(key);
      if (row != null) {
        return this.goTo(row, mark: mark, open: this._rows.holders(key));
      }
    }
    if (this.hiddenToWait) this.setState(() => this.hidden = false);
  }

  /// The most moves a jump makes, one a frame, to find its block.
  static const maxJumpMoves = 8;

  /// Scrolls so that block `key`, which the list has, shows its top near the
  /// top of the view, and if `mark`, marks it for a moment: a background that
  /// fades, or with animations off, that stays and then goes.
  ///
  /// The list is lazy, and a block's height is unknown until it is laid out.
  /// So the list moves to where the block likely is, judged from where the
  /// blocks laid out on the way were, and looks again once a frame has laid
  /// it out there, until the block is among them; then it moves to the
  /// block. While it looks, the list is hidden, so the moves don't show; a
  /// block already laid out takes one move, and hides nothing. After
  /// [maxJumpMoves] moves, the list stays where the last left it. The stacks
  /// and steps to `open` open once there, downward.
  void goTo(String key, {bool mark = true, List<String> open = const []}) {
    final jump = _Jump(key, mark: mark, open: open);
    this._jump = jump;
    this._move(jump);
  }

  /// Moves the list on its way to `jump`'s block, or ends the jump there.
  void _move(_Jump jump) {
    if (!this.mounted || this._jump != jump) return;
    final position = this.controller.position;
    // Picks the block to hold still among those this frame laid out.
    this.anchor.pick(position.pixels);

    // A block can go meanwhile, as after an edit.
    final index = this.indexes[jump.key];
    if (index == null) return this._end();

    for (final span in this.anchor._laidOut(this.indexes)) {
      jump.seen[span.index] = span;
    }
    final box = this.anchor.itemOf(jump.key);
    final to = (box == null ? this._guess(index, jump.seen) : _topOf(box))
        .clamp(position.minScrollExtent, position.maxScrollExtent);
    final there = box != null && (to - position.pixels).abs() < 0.5;
    if (there || jump.moves == maxJumpMoves) return this._end(jump);

    if (box == null && !this.hidden) this.setState(() => this.hidden = true);
    jump.moves++;
    position.jumpTo(to);
    _afterFrame(() => this._move(jump));
  }

  /// Ends the jump, showing the list, there unless `jump` is null: it marks
  /// the block there if the jump asks to, and opens the rows to open, holding
  /// its top still.
  void _end([_Jump? jump]) {
    this._jump = null;
    if (jump != null && jump.open.isNotEmpty) {
      for (final key in jump.open) {
        openRow(this.context, this.storage, key);
      }
      this.anchor.hold(jump.key);
    }
    final key = jump != null && jump.mark ? jump.key : null;
    this.setState(() {
      this.hidden = false;
      if (key != null) this.marked = key;
    });
    if (key == null) return;
    final still = MediaQuery.disableAnimationsOf(this.context);
    this.mark
      ..value = 1.0
      ..animateTo(0.0, curve: still ? const Threshold(1.0) : Curves.easeIn);
  }

  /// The scroll offset that shows `box`, a block laid out, with its top a
  /// little below the top of the view.
  static double _topOf(RenderBox box) {
    final above = Rect.fromLTRB(
      0,
      -Space.s400,
      box.size.width,
      box.size.height,
    );
    return RenderAbstractViewport.of(
      box,
    ).getOffsetToReveal(box, 1.0, rect: above).offset;
  }

  /// A scroll offset that likely shows the block at `index`, which isn't laid
  /// out, from the blocks `seen` laid out, with the block in the middle of
  /// the view. Between two blocks seen, the blocks share the space equally;
  /// past them, each takes the mean height of the blocks from the first seen
  /// to the last.
  double _guess(int index, SplayTreeMap<int, _Span> seen) {
    final position = this.controller.position;
    if (seen.isEmpty) {
      return position.maxScrollExtent * index / this.indexedKeys.length;
    }
    final (first, last) = (seen[seen.firstKey()]!, seen[seen.lastKey()]!);
    final below = seen[seen.lastKeyBefore(index)];
    final above = seen[seen.firstKeyAfter(index)];
    final height = below != null && above != null
        ? (above.start - below.end) / (above.index - below.index - 1)
        : (last.end - first.start) / (last.index - first.index + 1);
    final start = below != null
        ? below.end + (index - below.index - 1) * height
        : above!.start - (above.index - index) * height;
    return start + height / 2 - position.viewportDimension / 2;
  }

  void toBottom({bool animate = false}) {
    if (!this.controller.hasClients) return;
    // A block the user pressed holds still until the list scrolls, but a
    // jump to the bottom when already there doesn't scroll. So the block
    // lets go here, and the list follows the last block again.
    this.anchor.pick(0.0);
    if (animate) {
      this.controller.animateTo(
        0.0,
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeOutCubic,
      );
    } else {
      this.controller.jumpTo(0.0);
    }
  }

  bool onScroll(ScrollNotification notification) {
    if (notification.depth != 0) return false;
    final pixels = notification.metrics.pixels;
    // A layout that starts or ends a scroll tells of it at once, when the
    // button can no longer rebuild in this frame.
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      _afterFrame(() {
        if (!this.mounted || !this.controller.hasClients) return;
        this.showScrolledUp(this.controller.position.pixels);
      });
    } else {
      this.showScrolledUp(pixels);
    }
    // A long drag can reach beyond the rows the list has laid out.
    if (!this.anchor.pick(pixels) && !this._anchorPickWaits) {
      this._anchorPickWaits = true;
      _afterFrame(() {
        this._anchorPickWaits = false;
        if (!this.mounted || !this.controller.hasClients || this.anchor.holds) {
          return;
        }
        this.anchor.pick(this.controller.position.pixels);
      });
    }
    return false;
  }

  /// Shows the button to the bottom if the list, at `pixels`, is far from it.
  void showScrolledUp(double pixels) => this.scrolledUp.value = pixels > 160.0;

  /// Holds the block whose header the user pressed still by its top, as it
  /// opens or closes what is under the header.
  bool onToggled(DisclosureToggled toggled) {
    final row = toggled.context.findAncestorWidgetOfExactType<_AnchorProbe>();
    if (row != null) this.anchor.hold(row.blockKey);
    return true;
  }

  /// Row `row`'s widget: a block, a stack of them, or a turn's steps, whose
  /// rows are `stepped`.
  Widget rowView(ListRow row, {required bool last, bool stepped = false}) {
    final blocks = this.widget.blocks;
    final keys = this._rows.blockKeys;
    return switch (row) {
      StepsRow(:final rows, :final calls, :final failed, :final message) =>
        StepsView(
          stepsKey: _Rows.stepsKey(keys[rows.first.start]),
          calls: calls,
          failed: failed,
          message: message == null ? null : blocks[keys[message]],
          rows: [
            for (final row in rows)
              KeyedSubtree(
                key: ValueKey(keys[row.start]),
                child: this.rowView(row, last: false, stepped: true),
              ),
          ],
        ),
      BlockRow(:final start, :final end) when end - start == 1 => BlockView(
        block: blocks[keys[start]],
        actions: this.widget.actions,
        last: last,
        editing: keys[start] == this.widget.editing,
        stacked: stepped,
        request: switch (this._rows.requests[keys[start]]) {
          final message? => blocks[message],
          null => null,
        },
      ),
      BlockRow(:final start, :final end) => StackView(
        stackKey: _Rows.stackKey(keys[start]),
        lines: [for (final key in keys.sublist(start, end)) blocks[key]],
        actions: this.widget.actions,
        stepped: stepped,
      ),
    };
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: this._rows,
    builder: (context, _) {
      final keys = this._rows.keys;
      if (!identical(keys, this.indexedKeys)) {
        this.indexedKeys = keys;
        this.indexes = {for (final (i, key) in keys.reversed.indexed) key: i};
        // The blocks a jump saw are no longer at these indexes.
        this._jump?.seen.clear();
        // A jump may have waited for these blocks.
        this.onJump();
      }
      final head = this.widget.head;
      final physics = AnchoredScrollPhysics(
        anchor: this.anchor,
        parent: ScrollConfiguration.of(context).getScrollPhysics(context),
      );
      return IgnorePointer(
        ignoring: this.hidden,
        child: Opacity(
          opacity: this.hidden ? 0.0 : 1.0,
          child: Stack(
            children: [
              Focus(
                debugLabel: "Messages",
                skipTraversal: true,
                child: NotificationListener<ScrollNotification>(
                  onNotification: this.onScroll,
                  child: NotificationListener<DisclosureToggled>(
                    onNotification: this.onToggled,
                    child: PageStorage(
                      bucket: this.storage,
                      child: ListView.builder(
                        controller: this.controller,
                        reverse: true,
                        physics: physics,
                        padding: const EdgeInsets.symmetric(
                          vertical: Space.s400,
                        ),
                        itemCount: keys.length + (head == null ? 0 : 1),
                        findChildIndexCallback: (key) =>
                            this.indexes[(key as ValueKey<String>).value],
                        itemBuilder: (context, i) {
                          if (i == keys.length) return head!;
                          final at = keys.length - 1 - i;
                          final key = keys[at];
                          return _AnchorProbe(
                            key: ValueKey(key),
                            blockKey: key,
                            anchor: this.anchor,
                            child: _Mark(
                              strength: key == this.marked
                                  ? this.mark
                                  : kAlwaysDismissedAnimation,
                              child: this.rowView(
                                this._rows.ranges[at],
                                last: i == 0,
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ),
                ),
              ),
              Positioned(
                right: Space.s400,
                bottom: Space.s400,
                child: ValueListenableBuilder(
                  valueListenable: this.scrolledUp,
                  builder: (context, scrolledUp, _) => AnimatedScale(
                    scale: scrolledUp ? 1.0 : 0.0,
                    duration: const Duration(milliseconds: 150),
                    child: _ToBottomButton(
                      onPressed: () => this.toBottom(animate: true),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    },
  );
}

/// The list's rows, oldest first, as [foldRepeats] and [foldSteps] group
/// the blocks: regrouped as the blocks change, as a call comes to repeat
/// another or stops, or as the run ends, telling its listeners only if that
/// changed them.
class _Rows extends ChangeNotifier {
  _Rows(this.blocks, {required this._running}) {
    this.blocks.addListener(this._regroup);
    this._regroup();
  }

  final BlockList blocks;

  /// Whether the chat's turn runs, whose steps don't fold until it ends.
  bool _running;

  set running(bool running) {
    if (running == this._running) return;
    this._running = running;
    this._regroup();
  }

  /// The blocks' keys, as last grouped.
  List<String> blockKeys = const [];

  /// Each row, by its blocks in [blockKeys].
  List<ListRow> ranges = const [];

  /// Each row's key: its block's, its stack's, or its steps'.
  List<String> keys = const [];

  /// The message of each request whose turn has no steps, by its turn's
  /// last reply, or the note of a turn cut off with none, which shows what
  /// the request cost, as [replyCosts] says.
  Map<String, String> requests = const {};

  /// The calls' blocks, each of which regroups the rows as it changes.
  List<ValueListenable<Block>> _calls = const [];

  /// The key of a stack whose first call is `key`.
  static String stackKey(String key) => "$key-stack";

  /// The key of a turn's steps whose first block is `key`.
  static String stepsKey(String key) => "$key-steps";

  /// The key of the row that shows block `key`, if one does.
  String? rowOf(String key) {
    final at = this.blockKeys.indexOf(key);
    for (final (i, row) in this.ranges.indexed) {
      final shows = switch (row) {
        final BlockRow block => _holds(block, at),
        StepsRow(:final rows) => rows.any((row) => _holds(row, at)),
      };
      if (shows) return this.keys[i];
    }
    return null;
  }

  /// The keys of the stacks and steps that hold block `key`, outermost
  /// first: none if it is a row of its own.
  List<String> holders(String key) {
    final at = this.blockKeys.indexOf(key);
    for (final row in this.ranges) {
      switch (row) {
        case final BlockRow block when _holds(block, at):
          final BlockRow(:start, :end) = block;
          return end - start == 1 ? [] : [stackKey(this.blockKeys[start])];
        case StepsRow(:final rows):
          final inner = rows.where((row) => _holds(row, at)).firstOrNull;
          if (inner == null) continue;
          final first = this.blockKeys[rows.first.start];
          final stack = inner.end - inner.start == 1
              ? null
              : stackKey(this.blockKeys[inner.start]);
          return [stepsKey(first), ?stack];
        case BlockRow():
          continue;
      }
    }
    return [];
  }

  static bool _holds(BlockRow row, int at) => row.start <= at && at < row.end;

  void _regroup() {
    final blockKeys = this.blocks.keys;
    final keysChanged = !identical(blockKeys, this.blockKeys);
    if (keysChanged) {
      for (final call in this._calls) {
        call.removeListener(this._regroup);
      }
      this._calls = [
        for (final key in blockKeys)
          if (this.blocks[key].value.content is ToolCallBlockContent)
            this.blocks[key],
      ];
      for (final call in this._calls) {
        call.addListener(this._regroup);
      }
    }
    final contents = [
      for (final key in blockKeys) this.blocks[key].value.content,
    ];
    final ranges = foldSteps(
      contents,
      foldRepeats(contents),
      running: this._running,
    );
    if (!keysChanged && listEquals(ranges, this.ranges)) return;
    this.blockKeys = blockKeys;
    this.ranges = ranges;
    this.keys = List.unmodifiable([
      for (final row in ranges)
        switch (row) {
          BlockRow(:final start, :final end) when end - start == 1 =>
            blockKeys[start],
          BlockRow(:final start) => stackKey(blockKeys[start]),
          StepsRow(:final rows) => stepsKey(blockKeys[rows.first.start]),
        },
    ]);
    final costs = replyCosts(contents, ranges);
    this.requests = {
      for (final MapEntry(key: shows, value: message) in costs.entries)
        blockKeys[shows]: blockKeys[message],
    };
    this.notifyListeners();
  }

  @override
  void dispose() {
    this.blocks.removeListener(this._regroup);
    for (final call in this._calls) {
      call.removeListener(this._regroup);
    }
    super.dispose();
  }
}

/// A jump under way to block `key`.
class _Jump {
  _Jump(this.key, {required this.mark, required this.open});

  final String key;

  /// Whether the block shows marked once the list is there.
  final bool mark;

  /// The stacks and steps that open once the list is there.
  final List<String> open;

  /// Where each block laid out on the way was, by index. A frame drops the
  /// blocks out of view, so this keeps what each frame laid out.
  final SplayTreeMap<int, _Span> seen = SplayTreeMap();

  /// The moves made so far.
  int moves = 0;
}

class _ToBottomButton extends StatelessWidget {
  const _ToBottomButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Material(
      color: p.surface,
      shape: CircleBorder(side: BorderSide(color: p.border)),
      elevation: 2,
      shadowColor: LxColors.clearB200,
      child: IconButton(
        tooltip: "Scroll to the bottom",
        onPressed: this.onPressed,
        icon: const Icon(LxIcons.arrowDown, size: 20),
      ),
    );
  }
}

/// Where block `index` of the list starts and ends in it.
typedef _Span = ({int index, double start, double end});

/// The block that holds still while the user is scrolled up, the lowest that
/// starts in view, and its offset in the list. One whose header the user
/// pressed holds still by its top instead, even at the bottom.
class ScrollAnchor {
  final Set<_RenderAnchorProbe> _probes = {};
  RenderBox? _box;
  double _offset = 0.0;

  /// The probe of [_box] if it holds still by its top, [_offset] then that
  /// of its top.
  _RenderAnchorProbe? _held;

  /// Whether the keyboard moved since the list was last laid out.
  bool keyboardMoved = false;

  /// Whether a block, still laid out, holds still by its top.
  bool get holds => this._held != null && _layoutOffset(this._box!) != null;

  /// Holds block `key`, if it is laid out, still by its top until the list
  /// scrolls or picks again: as what is under a header the user pressed
  /// opens or closes, the list would else move the header with the block's
  /// top, as it grows upward.
  void hold(String key) {
    for (final probe in this._probes) {
      final item = probe.item;
      final offset = item == null ? null : _layoutOffset(item);
      if (probe.blockKey != key || offset == null) continue;
      this._box = item;
      this._offset = offset + probe.height;
      this._held = probe;
      return;
    }
  }

  /// Picks the block to hold still, for the list at `pixels`. Returns whether
  /// it found a laid-out block there.
  bool pick(double pixels) {
    this._box = null;
    this._held = null;
    var best = double.infinity;
    for (final probe in this._probes) {
      final item = probe.item;
      final offset = item == null ? null : _layoutOffset(item);
      if (offset == null || offset < pixels || offset >= best) continue;
      best = offset;
      this._box = item;
      this._offset = offset;
    }
    return this._box != null;
  }

  /// How far the anchor moved in the list since the last call, which records
  /// its new offset.
  double takeShift() {
    final box = this._box;
    var offset = box == null || !box.attached ? null : _layoutOffset(box);
    if (offset == null) return 0.0;
    offset += this._held?.height ?? 0.0;
    final shift = offset - this._offset;
    this._offset = offset;
    return shift;
  }

  /// Whether the keyboard moved, once a move: a frame can lay the list out
  /// in several passes, of which the first takes the move into account.
  bool takeKeyboardMoved() {
    final moved = this.keyboardMoved;
    this.keyboardMoved = false;
    return moved;
  }

  /// The list's item that holds block `key`, if it is laid out.
  RenderBox? itemOf(String key) {
    for (final probe in this._probes) {
      final item = probe.item;
      if (probe.blockKey == key &&
          item != null &&
          _layoutOffset(item) != null) {
        return item;
      }
    }
    return null;
  }

  /// The blocks laid out, by their index in `indexes`.
  List<_Span> _laidOut(Map<String, int> indexes) => [
    for (final probe in this._probes)
      if ((probe.item, indexes[probe.blockKey]) case (
        final item?,
        final index?,
      ))
        if (_layoutOffset(item) case final start?)
          (index: index, start: start, end: start + item.size.height),
  ];

  /// Where `box` is in the list, unless the list keeps it alive unshown.
  static double? _layoutOffset(RenderBox box) => switch (box.parentData) {
    final SliverMultiBoxAdaptorParentData data when !data.keptAlive =>
      data.layoutOffset,
    _ => null,
  };
}

/// The platform's physics, which also hold a scrolled-up view still while the
/// blocks below it change, and while the keyboard moves its bottom edge, as
/// [BlockListView] describes.
class AnchoredScrollPhysics extends ScrollPhysics {
  const AnchoredScrollPhysics({required this.anchor, super.parent});

  final ScrollAnchor anchor;

  @override
  AnchoredScrollPhysics applyTo(ScrollPhysics? ancestor) =>
      AnchoredScrollPhysics(
        anchor: this.anchor,
        parent: this.buildParent(ancestor),
      );

  @override
  double adjustPositionForNewDimensions({
    required ScrollMetrics oldPosition,
    required ScrollMetrics newPosition,
    required bool isScrolling,
    required double velocity,
  }) {
    final pixels = super.adjustPositionForNewDimensions(
      oldPosition: oldPosition,
      newPosition: newPosition,
      isScrolling: isScrolling,
      velocity: velocity,
    );
    // Where the list is now: it may have jumped since it was last laid out.
    final atBottom = newPosition.pixels <= 0.5;
    // What the keyboard took of a scrolled-up view, or gave back. At the
    // bottom, the list moves with the keyboard.
    final keyboardMoved = this.anchor.takeKeyboardMoved();
    final covered = keyboardMoved && !atBottom
        ? oldPosition.viewportDimension - newPosition.viewportDimension
        : 0.0;
    // At the bottom, the list follows the last block, unless a block holds
    // still by its top.
    final follows = atBottom && !this.anchor.holds;
    final shift = covered + (follows ? 0.0 : this.anchor.takeShift());
    if (shift == 0.0) return pixels;
    return (newPosition.pixels + shift).clamp(
      newPosition.minScrollExtent,
      newPosition.maxScrollExtent,
    );
  }
}

/// Registers its list item, block `blockKey`'s, with the anchor while it is
/// laid out.
class _AnchorProbe extends SingleChildRenderObjectWidget {
  const _AnchorProbe({
    super.key,
    required this.blockKey,
    required this.anchor,
    super.child,
  });

  final String blockKey;
  final ScrollAnchor anchor;

  @override
  _RenderAnchorProbe createRenderObject(BuildContext context) =>
      _RenderAnchorProbe(this.blockKey, this.anchor);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderAnchorProbe renderObject,
  ) => renderObject.blockKey = this.blockKey;
}

class _RenderAnchorProbe extends RenderProxyBox {
  _RenderAnchorProbe(this.blockKey, this.anchor);

  String blockKey;
  final ScrollAnchor anchor;

  /// Its height as last laid out, which the anchor reads as the list lays
  /// out, when only the list may read its items' sizes.
  double height = 0.0;

  /// The list's child that contains this probe, whose layout offset the list
  /// sets.
  RenderBox? get item {
    RenderObject? node = this;
    while (node is RenderBox) {
      if (node.parentData is SliverMultiBoxAdaptorParentData) return node;
      node = node.parent;
    }
    return null;
  }

  @override
  void performLayout() {
    super.performLayout();
    this.height = this.size.height;
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    this.anchor._probes.add(this);
  }

  @override
  void detach() {
    this.anchor._probes.remove(this);
    super.detach();
  }
}

/// A block's background while it shows marked, at `strength`, from 1, the
/// mark's full colour, to 0, none.
class _Mark extends StatelessWidget {
  const _Mark({required this.strength, required this.child});

  final Animation<double> strength;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = LxPalette.of(context).link.withValues(alpha: 0.18);
    return AnimatedBuilder(
      animation: this.strength,
      builder: (context, child) => ColoredBox(
        color: color.withValues(alpha: color.a * this.strength.value),
        child: child,
      ),
      child: this.child,
    );
  }
}
