// The open chat's blocks as a scrolling list, newest at the bottom.

import 'dart:collection' show SplayTreeMap;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:lexe_bot/store.dart' show BlockJump, BlockList;
import 'package:lexe_bot/style.dart' show LxColors, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, BlockView;

/// The open chat's blocks. While the user is at the bottom, the list follows
/// the last block as it streams; once they scroll up, it holds still.
///
/// The list is reversed, so it opens at the bottom of a long chat without
/// estimating its height, and a growing last block grows upward. A block that
/// grows or arrives below the user's view would then push what they read up
/// the screen, so the list's physics move the scroll offset by as much, in
/// the same frame.
///
/// It can also go to a block, as a search hit opens its message, or a switch
/// of versions shows the message they hang from: see
/// [BlockListViewState.goTo].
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
    with SingleTickerProviderStateMixin {
  final ScrollController controller = ScrollController();
  final ScrollAnchor anchor = ScrollAnchor();
  final ValueNotifier<bool> scrolledUp = ValueNotifier(false);

  /// What the open chat's blocks keep by key, such as which the user opened.
  PageStorageBucket storage = PageStorageBucket();

  /// Each key's index in the reversed list, for the keys of [indexedKeys].
  Map<String, int> indexes = const {};
  List<String> indexedKeys = const [];

  /// Whether the list shows nothing and takes no input, which it does only
  /// while a jump waits for its chat or looks for its block.
  bool hidden = false;

  /// Whether a jump waits for the frame to end.
  bool jumpWaits = false;

  /// The jump under way, if any.
  _Jump? _jump;

  /// The block last gone to, and its mark's strength, from 1 to 0.
  String? marked;
  late final AnimationController mark;

  @override
  void initState() {
    super.initState();
    this.mark = AnimationController(
      vsync: this,
      duration: const Duration(seconds: 2),
    );
    this.widget.jump?.addListener(this.onJump);
    this.hidden = this.jumpsHere;
    this.onJump();
  }

  @override
  void didUpdateWidget(BlockListView oldWidget) {
    super.didUpdateWidget(oldWidget);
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
    this.widget.jump?.removeListener(this.onJump);
    this.controller.dispose();
    this.scrolledUp.dispose();
    this.mark.dispose();
    super.dispose();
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
      if (this.indexes.containsKey(key)) return this.goTo(key, mark: mark);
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
  /// [maxJumpMoves] moves, the list stays where the last left it.
  void goTo(String key, {bool mark = true}) {
    final jump = _Jump(key, mark: mark);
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
    if (index == null) return this._end(null);

    for (final span in this.anchor._laidOut(this.indexes)) {
      jump.seen[span.index] = span;
    }
    final box = this.anchor.itemOf(jump.key);
    final to = (box == null ? this._guess(index, jump.seen) : _topOf(box))
        .clamp(position.minScrollExtent, position.maxScrollExtent);
    final there = box != null && (to - position.pixels).abs() < 0.5;
    if (there || jump.moves == maxJumpMoves) {
      return this._end(jump.mark ? jump.key : null);
    }

    if (box == null && !this.hidden) this.setState(() => this.hidden = true);
    jump.moves++;
    position.jumpTo(to);
    _afterFrame(() => this._move(jump));
  }

  /// Ends the jump, showing the list, and marks block `key` if given.
  void _end(String? key) {
    this._jump = null;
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
    this.scrolledUp.value = pixels > 160.0;
    this.anchor.pick(pixels);
    return false;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: this.widget.blocks,
    builder: (context, _) {
      final keys = this.widget.blocks.keys;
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
              NotificationListener<ScrollNotification>(
                onNotification: this.onScroll,
                child: PageStorage(
                  bucket: this.storage,
                  child: ListView.builder(
                    controller: this.controller,
                    reverse: true,
                    physics: physics,
                    padding: const EdgeInsets.symmetric(vertical: Space.s400),
                    itemCount: keys.length + (head == null ? 0 : 1),
                    findChildIndexCallback: (key) =>
                        this.indexes[(key as ValueKey<String>).value],
                    itemBuilder: (context, i) {
                      if (i == keys.length) return head!;
                      final key = keys[keys.length - 1 - i];
                      return _AnchorProbe(
                        key: ValueKey(key),
                        blockKey: key,
                        anchor: this.anchor,
                        child: _Mark(
                          strength: key == this.marked
                              ? this.mark
                              : kAlwaysDismissedAnimation,
                          child: BlockView(
                            block: this.widget.blocks[key],
                            actions: this.widget.actions,
                            last: i == 0,
                            editing: key == this.widget.editing,
                          ),
                        ),
                      );
                    },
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

/// A jump under way to block `key`.
class _Jump {
  _Jump(this.key, {required this.mark});

  final String key;

  /// Whether the block shows marked once the list is there.
  final bool mark;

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
/// starts in view, and its offset in the list.
class ScrollAnchor {
  final Set<_RenderAnchorProbe> _probes = {};
  RenderBox? _box;
  double _offset = 0.0;

  /// Picks the block to hold still, for the list at `pixels`.
  void pick(double pixels) {
    this._box = null;
    var best = double.infinity;
    for (final probe in this._probes) {
      final item = probe.item;
      final offset = item == null ? null : _layoutOffset(item);
      if (offset == null || offset < pixels || offset >= best) continue;
      best = offset;
      this._box = item;
      this._offset = offset;
    }
  }

  /// How far the anchor moved in the list since the last call, which records
  /// its new offset.
  double takeShift() {
    final box = this._box;
    final offset = box == null || !box.attached ? null : _layoutOffset(box);
    if (offset == null) return 0.0;
    final shift = offset - this._offset;
    this._offset = offset;
    return shift;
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
/// blocks below it change, as [BlockListView] describes.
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
    // At the bottom, the list follows the last block.
    if (oldPosition.pixels <= 0.5) return pixels;
    final shift = this.anchor.takeShift();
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
