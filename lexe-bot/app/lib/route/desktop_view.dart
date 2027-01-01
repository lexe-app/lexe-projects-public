// The view of a cloud home's desktop, over the whole screen.

import 'dart:async' show Completer, unawaited;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppDesktopView, AppDesktopViewInterface;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ClosedDesktopScreenEvent,
        ControlLapsedDesktopScreenEvent,
        DesktopClosed,
        DesktopScreenEvent,
        DesktopStep,
        FrameDesktopScreenEvent,
        StepDesktopScreenEvent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/desktop_view.dart'
    show OpenDesktopView, desktopWaitWords;
import 'package:lexe_bot/live_view.dart' show leaveKeys;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, Spinner, isDesktop, smallButton;
import 'package:lexe_bot/widget/homes.dart'
    show homeStatus, wakeNote, wakeRefused;
import 'package:lexe_bot/widget/live_stage.dart'
    show LiveStage, StageFrame, StageKeys;

/// Opens the view of home `home`'s desktop over the whole screen, which
/// wakes the desktop.
Future<void> openDesktopView(
  BuildContext context,
  ClientStore store, {
  required String home,
}) => Navigator.of(context).push(
  MaterialPageRoute(
    fullscreenDialog: true,
    builder: (_) =>
        DesktopViewPage(open: store.desktopView, store: store, home: home),
  ),
);

/// The least width at which the head is one row, and at which the lines of
/// its state are beside the state, not below it.
const double _oneRowWidth = 1120;
const double _besideWidth = 640;

/// The view of home `home`'s desktop, as `open` opens it: view only, until
/// the person takes control. Close and Back close it, and it is hidden while
/// the app is or while another page covers it. Its screen is a [LiveStage],
/// whose keys go by their codes.
class DesktopViewPage extends StatefulWidget {
  const DesktopViewPage({
    super.key,
    required this.open,
    required this.store,
    required this.home,
    this.decode = decodePixels,
  });

  final OpenDesktopView open;

  /// The homes and the credit, for the wait and for a desktop that can't
  /// wake.
  final ClientStore store;
  final String home;

  /// Decodes a frame's pixels.
  final Future<ui.Image> Function(Uint8List pixels, int width, int height)
  decode;

  @override
  State<DesktopViewPage> createState() => _DesktopViewPageState();
}

/// Decodes a frame's RGBA pixels, `width` by `height`.
Future<ui.Image> decodePixels(Uint8List pixels, int width, int height) {
  final image = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    pixels,
    width,
    height,
    ui.PixelFormat.rgba8888,
    image.complete,
  );
  return image.future;
}

class _DesktopViewPageState extends State<DesktopViewPage> {
  AppDesktopViewInterface? view;
  bool ended = false;

  /// The step the view told last: none until it tells one.
  DesktopStep? step;
  StageFrame? frame;

  /// Why the view closed, once it has.
  ({DesktopClosed cause, String why})? closed;
  bool controlling = false;

  /// Control lapsed, which the page says until the person takes it again.
  bool lapsed = false;

  /// The app is hidden, or another page covers this one.
  bool hidden = false;
  bool covered = false;

  final controlButton = FocusNode();
  final keys = StageKeys();

  @override
  void initState() {
    super.initState();
    unawaited(this.run());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final covered = !(ModalRoute.of(this.context)?.isCurrent ?? true);
    if (covered == this.covered) return;
    this.covered = covered;
    this.tellHidden();
  }

  @override
  void dispose() {
    this.ended = true;
    this.letGo();
    this.frame?.image.dispose();
    this.controlButton.dispose();
    this.keys.dispose();
    super.dispose();
  }

  /// Opens the view, then shows what it tells until it closes.
  Future<void> run() async {
    final view = this.widget.open(this.widget.home);
    this.view = view;
    this.tellHidden();
    while (!this.ended) {
      final event = (await view.next()).event;
      if (this.ended || !await this.show(event)) return;
    }
  }

  /// Shows `event`; false once the view closed.
  Future<bool> show(DesktopScreenEvent event) async {
    switch (event) {
      case StepDesktopScreenEvent(:final step):
        // A stream opened again draws its own screen.
        final last = step == DesktopStep.open ? null : this.frame;
        this.setState(() {
          this.step = step;
          if (last != null) this.frame = null;
        });
        last?.image.dispose();
      case FrameDesktopScreenEvent(:final pixels, :final width, :final height):
        final image = await this.widget.decode(pixels, width, height);
        if (this.ended) {
          image.dispose();
          return false;
        }
        // The image drawn holds its own handle, so the last one goes at once.
        final last = this.frame?.image;
        final page = Size(width.toDouble(), height.toDouble());
        this.setState(() => this.frame = (image: image, page: page));
        last?.dispose();
      case ControlLapsedDesktopScreenEvent():
        this.setState(() {
          this.controlling = false;
          this.lapsed = true;
        });
      case ClosedDesktopScreenEvent(:final cause, :final why):
        this.setState(() {
          this.closed = (cause: cause, why: why);
          this.controlling = false;
          this.lapsed = false;
        });
        return false;
    }
    return true;
  }

  void tellHidden() =>
      this.view?.setHidden(hidden: this.hidden || this.covered);

  /// Takes the control of the desktop if `take`, else gives it up.
  void control(bool take) {
    this.setState(() {
      this.controlling = take;
      this.lapsed = false;
    });
    this.view?.setControl(take: take);
  }

  /// Opens the desktop that slept again, which wakes it.
  void wake() {
    this.letGo();
    this.setState(() {
      this.closed = null;
      this.step = null;
    });
    unawaited(this.run());
  }

  /// Closes the view and lets it go.
  void letGo() {
    final view = this.view;
    this.view = null;
    view?.close();
    if (view is AppDesktopView) view.dispose();
  }

  /// Opens the credit page in this page's place.
  void seeCredit() {
    final navigator = Navigator.of(this.context);
    navigator.pop();
    unawaited(openCredits(navigator.context, this.widget.store));
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);

    return Scaffold(
      backgroundColor: p.background,
      body: SafeArea(
        child: Semantics(
          container: true,
          label: "Desktop",
          explicitChildNodes: true,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              LayoutBuilder(
                builder: (context, box) => this.head(context, box.maxWidth),
              ),
              Expanded(
                child: ColoredBox(
                  color: p.sunken,
                  child: LiveStage(
                    frame: this.frame,
                    cover: this.cover(context),
                    control: this.controlling,
                    keysByCode: true,
                    keys: this.keys,
                    onInput: (events) => this.view?.input(events: events),
                    onLeave: this.controlButton.requestFocus,
                    onHidden: (hidden) {
                      this.hidden = hidden;
                      this.tellHidden();
                    },
                    label: "The desktop's screen",
                    typeLabel: "Type to the desktop",
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// The head, `width` wide: the title, the state and what it means, and the
  /// buttons. Each place is as large as the largest of what it shows by turns
  /// ([IndexedStack]), so that the screen below never moves.
  Widget head(BuildContext context, double width) {
    final p = LxPalette.of(context);
    final home = this.widget.store.home(this.widget.home);
    final words = context.fonts.fontUI.copyWith(fontSize: Fonts.size200);
    final muted = words.copyWith(color: p.fgSecondary);
    final oneRow = width >= _oneRowWidth;
    final beside = width >= _besideWidth;

    final title = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          "Desktop",
          style: context.fonts.fontUI.copyWith(
            fontSize: Fonts.size250,
            fontVariations: [context.fonts.weightMedium],
          ),
        ),
        if (home != null)
          Text(
            home.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
      ],
    );

    Widget doing(IconData icon, String name) => Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(icon, size: 16),
        const SizedBox(width: Space.s100),
        Flexible(
          child: Text(
            name,
            style: words.copyWith(fontVariations: [context.fonts.weightMedium]),
          ),
        ),
      ],
    );
    final state = Semantics(
      liveRegion: true,
      child: IndexedStack(
        alignment: AlignmentDirectional.centerStart,
        index: this.closed != null
            ? 2
            : this.controlling
            ? 1
            : 0,
        children: [
          doing(LxIcons.visibility, "View only"),
          doing(LxIcons.pointer, "You have control"),
          doing(LxIcons.visibility, "Closed"),
        ],
      ),
    );

    final lines = IndexedStack(
      alignment: beside
          ? AlignmentDirectional.centerStart
          : AlignmentDirectional.topStart,
      index: this.controlling
          ? 0
          : this.lapsed
          ? 1
          : null,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              "Your agent's browser waits while you have control.",
              style: words,
            ),
            Text(
              isDesktop
                  ? "What you type goes to the desktop, including "
                        "Escape. Press $leaveKeys to come back here."
                  // A phone has no Escape key to leave the desktop by.
                  : "What you type goes to the desktop, including Escape.",
              style: muted,
            ),
          ],
        ),
        Text("Control ended after 2 minutes without input.", style: words),
      ],
    );

    final keyboard = [
      if (!isDesktop) ...[
        const SizedBox(width: Space.s200),
        IndexedStack(
          index: this.controlling ? 0 : null,
          children: [
            OutlinedButton.icon(
              onPressed: this.keys.raise,
              style: smallButton(context),
              icon: const Icon(LxIcons.keyboard, size: 16),
              label: const Text("Keyboard"),
            ),
          ],
        ),
      ],
    ];

    return Padding(
      padding: const EdgeInsets.all(Space.s200),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              IconButton(
                tooltip: "Close",
                onPressed: () => Navigator.of(context).pop(),
                icon: const Icon(LxIcons.close),
              ),
              const SizedBox(width: Space.s200),
              if (oneRow) ...[
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 160),
                  child: title,
                ),
                const SizedBox(width: Space.s500),
                state,
                const SizedBox(width: Space.s600),
                Expanded(child: lines),
                ...keyboard,
              ] else
                Expanded(child: title),
              const SizedBox(width: Space.s200),
              // Only while there is a desktop to control.
              if (this.controlling ||
                  (this.step == DesktopStep.open && this.closed == null))
                ConstrainedBox(
                  // Leaves room for the title, however large the text.
                  constraints: BoxConstraints(maxWidth: width * 0.6),
                  child: this.controlSwitch(),
                ),
              const SizedBox(width: Space.s200),
            ],
          ),
          if (!oneRow)
            Padding(
              padding: const EdgeInsets.fromLTRB(
                Space.s200,
                Space.s200,
                Space.s200,
                0,
              ),
              child: beside
                  ? Row(
                      children: [
                        state,
                        const SizedBox(width: Space.s600),
                        Expanded(child: lines),
                        ...keyboard,
                      ],
                    )
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Row(
                          children: [
                            Expanded(child: state),
                            ...keyboard,
                          ],
                        ),
                        const SizedBox(height: Space.s100),
                        lines,
                      ],
                    ),
            ),
        ],
      ),
    );
  }

  /// The button that takes control, outlined, or gives it up, filled: as wide
  /// either way.
  Widget controlSwitch() {
    final label = IndexedStack(
      alignment: Alignment.center,
      index: this.controlling ? 1 : 0,
      children: const [
        Text("Take control", textAlign: TextAlign.center),
        Text("Stop controlling", textAlign: TextAlign.center),
      ],
    );
    void onPressed() => this.control(!this.controlling);
    return this.controlling
        ? FilledButton(
            focusNode: this.controlButton,
            onPressed: onPressed,
            style: smallButton(this.context),
            child: label,
          )
        : OutlinedButton(
            focusNode: this.controlButton,
            onPressed: onPressed,
            // The view's main action: a stronger outline than the theme's.
            style: smallButton(this.context).copyWith(
              side: WidgetStatePropertyAll(
                BorderSide(
                  color: LxPalette.of(this.context).fgTertiary,
                  width: 1.5,
                ),
              ),
            ),
            child: label,
          );
  }

  /// What shows in the screen's place, if anything: why the view closed, or
  /// its wait until the first frame.
  Widget? cover(BuildContext context) {
    final closed = this.closed;
    if (closed == null && this.frame != null) return null;
    final store = this.widget.store;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(Space.s500),
        child: ListenableBuilder(
          listenable: Listenable.merge([store.homes, store.credits]),
          builder: (context, _) => closed == null
              ? this.wait(context)
              : this.closedNote(context, closed),
        ),
      ),
    );
  }

  /// The step's words, and while the desktop wakes, what the wake asks.
  Widget wait(BuildContext context) {
    final p = LxPalette.of(context);
    final step = this.step;
    // Open, the screen draws once its server first paints it.
    final words = step == null
        ? null
        : desktopWaitWords(step) ?? desktopWaitWords(DesktopStep.connecting);
    final home = this.widget.store.home(this.widget.home);
    final note = step == DesktopStep.waking && home != null
        ? wakeNote(home)
        : null;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Spinner(size: 16),
            if (words != null) ...[
              const SizedBox(width: Space.s300),
              Flexible(
                child: Text(
                  words,
                  style: context.fonts.fontUI.copyWith(
                    fontSize: Fonts.size200,
                    color: p.fgSecondary,
                  ),
                ),
              ),
            ],
          ],
        ),
        if (note != null) ...[
          const SizedBox(height: Space.s200),
          Text(
            note,
            textAlign: TextAlign.center,
            style: context.fonts.fontUI.copyWith(
              fontSize: Fonts.size100,
              color: p.fgSecondary,
            ),
          ),
        ],
      ],
    );
  }

  /// Why the view closed, and what the person can do about it: wake a
  /// desktop that slept, see the credit that a wake wants, or see the plan
  /// that brings Cloud's computer.
  Widget closedNote(
    BuildContext context,
    ({DesktopClosed cause, String why}) closed,
  ) {
    final p = LxPalette.of(context);
    final store = this.widget.store;
    final home = store.home(this.widget.home);
    final credits = store.readCredit;
    final stuck = closed.cause == DesktopClosed.cannotWake && home != null;
    // Cloud without its computer is no fault, so its note is plain text.
    final bare =
        closed.cause == DesktopClosed.withoutComputer ||
        closed.cause == DesktopClosed.computerAtNextWake;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (bare)
          Text(
            closed.why,
            style: context.fonts.fontUI.copyWith(
              fontSize: Fonts.size200,
              height: 1.35,
            ),
          )
        else
          ErrorLine(closed.why),
        if (stuck) ...[
          const SizedBox(height: Space.s200),
          Text(
            homeStatus(home, credits),
            style: context.fonts.fontUI.copyWith(
              fontSize: Fonts.size200,
              color: p.fgSecondary,
            ),
          ),
        ],
        if (stuck && wakeRefused(home, credits)) ...[
          const SizedBox(height: Space.s300),
          OutlinedButton(
            onPressed: this.seeCredit,
            style: smallButton(context),
            child: const Text("See your credit"),
          ),
        ] else if (closed.cause == DesktopClosed.withoutComputer) ...[
          const SizedBox(height: Space.s300),
          OutlinedButton(
            onPressed: this.seeCredit,
            style: smallButton(context),
            child: const Text("See the plan"),
          ),
        ] else if (closed.cause == DesktopClosed.slept) ...[
          const SizedBox(height: Space.s300),
          OutlinedButton.icon(
            // A desktop that slept offers its wake, which takes the focus.
            autofocus: true,
            onPressed: this.wake,
            style: smallButton(context),
            icon: const Icon(LxIcons.run, size: 16),
            label: const Text("Wake Cloud"),
          ),
        ],
      ],
    );
  }
}
