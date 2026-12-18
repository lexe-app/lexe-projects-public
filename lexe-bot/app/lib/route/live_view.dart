// The live view of a chat's tab in its home's browser, over the whole
// screen.

import 'dart:async' show unawaited;
import 'dart:math' show min;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppLiveView, AppLiveViewInterface, FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ClosedLiveViewEvent,
        FrameLiveViewEvent,
        KeyLiveInput,
        LiveButton,
        LiveControl,
        LiveInput,
        LiveKeyAct,
        LivePointerAct,
        LiveViewEvent,
        LiveViewState,
        PausedLiveViewEvent,
        StateLiveViewEvent,
        WheelLiveInput;
import 'package:flutter/gestures.dart'
    show
        PointerDeviceKind,
        PointerDownEvent,
        PointerEvent,
        PointerPanZoomUpdateEvent,
        PointerScrollEvent,
        PointerSignalEvent,
        PointerUpEvent;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show
        HardwareKeyboard,
        KeyDownEvent,
        KeyEvent,
        KeyRepeatEvent,
        KeyUpEvent,
        LogicalKeyboardKey,
        PhysicalKeyboardKey,
        SystemChannels;
import 'package:lexe_bot/live_view.dart'
    show
        OpenLiveView,
        PagePoint,
        Pinch,
        Press,
        Zoom,
        keyDown,
        keysSentinel,
        leaveKeys,
        liveButton,
        liveWaitWords,
        noZoom,
        pagePoint,
        pinch,
        pinched,
        pointerAt,
        press,
        tap,
        tapSlop,
        typed;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, Spinner, isDesktop, smallButton;

/// Opens the live view of chat `chat`'s tab on home `home` over the whole
/// screen, taking the tab's control once it shows if `control`.
Future<void> openLiveView(
  BuildContext context,
  ClientStore store, {
  required String chat,
  required String home,
  required bool control,
}) => Navigator.of(context).push(
  MaterialPageRoute(
    fullscreenDialog: true,
    builder: (_) => LiveViewPage(
      open: store.liveView,
      store: store,
      chat: chat,
      home: home,
      control: control,
    ),
  ),
);

/// The live view of chat `chat`'s tab on home `home`, as `open` opens it.
/// It takes the tab's control once the tab shows if `control`. Close and
/// Back close it, which gives back the control, and it is hidden while the
/// app is.
///
/// In control, the mouse and the keys go to the page, and a typed
/// character comes as text, as a phone's keyboard's and an input method's
/// do. By touch, a tap clicks and one finger scrolls. Two fingers zoom the
/// frame here and send nothing, and watching, one finger moves the zoomed
/// frame.
class LiveViewPage extends StatefulWidget {
  const LiveViewPage({
    super.key,
    required this.open,
    required this.store,
    required this.chat,
    required this.home,
    this.control = false,
    this.decode = decodeFrame,
  });

  final OpenLiveView open;

  /// The homes and the credit, for the wait before the first frame.
  final ClientStore store;
  final String chat;
  final String home;
  final bool control;

  /// Decodes a frame's picture.
  final Future<ui.Image> Function(Uint8List data) decode;

  @override
  State<LiveViewPage> createState() => _LiveViewPageState();
}

/// Decodes a frame's picture, keeping no copy, as an image cache would.
Future<ui.Image> decodeFrame(Uint8List data) async {
  final codec = await ui.instantiateImageCodec(data);
  final frame = await codec.getNextFrame();
  codec.dispose();
  return frame.image;
}

/// A frame, decoded, and the page's viewport it shows.
typedef _Frame = ({ui.Image image, Size page});

/// The fingers' touch: where it started, where it was last, the zoom then,
/// the pinch since a second finger came, and whether it moved.
typedef _Touch = ({
  Offset start,
  Offset last,
  Zoom zoom,
  Pinch? from,
  bool moved,
});

class _LiveViewPageState extends State<LiveViewPage> {
  AppLiveViewInterface? view;
  bool ended = false;

  /// The tab as last told, and its last frame.
  LiveViewState? tab;
  _Frame? frame;

  /// The home's words once the view closed.
  String? closed;
  bool paused = false;

  /// A take or give back waits for the home.
  bool busy = false;
  String? refused;
  Zoom zoom = noZoom;

  /// The tab showed, so the control asked for on opening was taken.
  bool shown = false;
  int stageWidth = 0;

  late final AppLifecycleListener lifecycle;
  final controlButton = FocusNode();
  final keys = FocusNode();
  final text = TextEditingController(text: keysSentinel);

  /// The keys down on the page, to let go of when it loses them.
  final held = <PhysicalKeyboardKey, KeyLiveInput>{};

  /// The mouse button down on the page, and the last press, for its clicks.
  Press? pressed;
  Press? lastPress;

  /// The fingers on the frame, and the touch they make.
  final fingers = <int, Offset>{};
  _Touch? touch;

  bool get mine => this.tab?.control == LiveControl.mine;

  @override
  void initState() {
    super.initState();
    this.lifecycle = AppLifecycleListener(onStateChange: this.lifecycleChanged);
    this.text.addListener(this.textChanged);
    this.keys.addListener(() {
      if (!this.keys.hasFocus) this.letGo();
    });
    unawaited(this.run());
  }

  @override
  void dispose() {
    this.ended = true;
    this.lifecycle.dispose();
    final view = this.view;
    view?.close();
    if (view is AppLiveView) view.dispose();
    this.frame?.image.dispose();
    this.controlButton.dispose();
    this.keys.dispose();
    this.text.dispose();
    super.dispose();
  }

  /// Opens the view, then shows what it tells until it closes.
  Future<void> run() async {
    final AppLiveViewInterface view;
    try {
      final window = ui.PlatformDispatcher.instance.views.first;
      view = this.widget.open(
        this.widget.chat,
        window.physicalSize.width.round(),
      );
    } on FailedCallException catch (e) {
      this.setState(() => this.closed = e.error.message);
      return;
    }
    this.view = view;
    while (!this.ended) {
      final event = (await view.next()).event;
      if (this.ended || !await this.show(event)) return;
    }
  }

  /// Shows `event`; false once the view closed.
  Future<bool> show(LiveViewEvent event) async {
    switch (event) {
      case FrameLiveViewEvent(
        :final data,
        :final width,
        :final height,
        :final view,
      ):
        final image = await this.widget.decode(data);
        if (this.ended) {
          image.dispose();
          return false;
        }
        // The image drawn holds its own handle, so the last one goes at once.
        final last = this.frame?.image;
        final page = Size(width.toDouble(), height.toDouble());
        this.setState(() => this.frame = (image: image, page: page));
        last?.dispose();
        this.told(view);
      case StateLiveViewEvent(:final view):
        this.told(view);
      case PausedLiveViewEvent():
        this.setState(() => this.paused = true);
      case ClosedLiveViewEvent(:final why):
        this.setState(() => this.closed = why);
        return false;
    }
    return true;
  }

  void told(LiveViewState state) {
    final was = this.mine;
    this.setState(() => this.tab = state);
    if (this.widget.control && !this.shown && !this.mine) {
      unawaited(this.take(true));
    }
    this.shown = true;
    // A keyboard's person types to the page next; a phone's taps first.
    if (this.mine && !was && isDesktop) {
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => this.keys.requestFocus(),
      );
    }
  }

  /// Takes the tab's control, or gives it back; says a refusal.
  Future<void> take(bool take) async {
    final view = this.view;
    if (view == null || this.busy) return;
    this.setState(() {
      this.busy = true;
      this.refused = null;
    });
    String? refused;
    try {
      await (take ? view.takeControl() : view.giveBack());
    } on FailedCallException catch (e) {
      refused = e.error.message;
    }
    if (!this.mounted) return;
    this.setState(() {
      this.busy = false;
      this.refused = refused;
    });
  }

  /// Raises the device's keyboard, whose text goes to the page.
  void raiseKeyboard() {
    if (!this.keys.hasFocus) return this.keys.requestFocus();
    // The keys keep the focus once their keyboard is put away.
    unawaited(SystemChannels.textInput.invokeMethod<void>("TextInput.show"));
  }

  void goOn() {
    this.setState(() => this.paused = false);
    this.view?.goOn();
  }

  void lifecycleChanged(AppLifecycleState state) {
    final hidden = switch (state) {
      AppLifecycleState.resumed => false,
      AppLifecycleState.hidden ||
      AppLifecycleState.paused ||
      AppLifecycleState.detached => true,
      AppLifecycleState.inactive => null,
    };
    if (hidden != null) this.view?.setHidden(hidden: hidden);
  }

  /// Hands the view `events` in control. Watching, it hands none: the view
  /// still counts the person as there.
  void send(List<LiveInput> events) =>
      this.view?.input(events: this.mine ? events : const []);

  /// The page's point under `local`, a point of the frame's `box`.
  PagePoint at(Offset local, Size box) =>
      pagePoint(local, this.zoom, box, this.frame!.page);

  // --- The mouse, the pen and the trackpad --- //

  void pointerDown(PointerDownEvent e, Size box) {
    if (e.kind == PointerDeviceKind.touch) return this.touchDown(e);
    final button = liveButton(e.buttons);
    if (button == null) return;
    if (this.mine) this.keys.requestFocus();
    final last = press(
      this.lastPress,
      e.timeStamp,
      this.at(e.localPosition, box),
      button,
    );
    this.lastPress = this.pressed = last;
    this.send([
      pointerAt(LivePointerAct.down, last.point, button, last.clicks),
    ]);
  }

  void pointerMove(PointerEvent e, Size box) {
    if (e.kind == PointerDeviceKind.touch) return this.touchMove(e, box);
    final button = this.pressed?.button ?? LiveButton.left;
    final point = this.at(e.localPosition, box);
    this.send([pointerAt(LivePointerAct.move, point, button, 0)]);
  }

  void pointerUp(PointerEvent e, Size box) {
    if (e.kind == PointerDeviceKind.touch) {
      return this.touchUp(e, box, lifted: e is PointerUpEvent);
    }
    final pressed = this.pressed;
    if (pressed == null) return;
    this.pressed = null;
    final point = this.at(e.localPosition, box);
    this.send([
      pointerAt(LivePointerAct.up, point, pressed.button, pressed.clicks),
    ]);
  }

  void wheel(PointerSignalEvent e, Size box) {
    if (e is! PointerScrollEvent) return;
    final point = this.at(e.localPosition, box);
    this.send([
      WheelLiveInput(
        x: point.x,
        y: point.y,
        dx: e.scrollDelta.dx.round(),
        dy: e.scrollDelta.dy.round(),
      ),
    ]);
  }

  /// Two fingers on a trackpad scroll the page.
  void trackpad(PointerPanZoomUpdateEvent e, Size box) {
    final point = this.at(e.localPosition, box);
    this.send([
      WheelLiveInput(
        x: point.x,
        y: point.y,
        dx: -e.localPanDelta.dx.round(),
        dy: -e.localPanDelta.dy.round(),
      ),
    ]);
  }

  // --- Fingers --- //

  void touchDown(PointerDownEvent e) {
    final point = e.localPosition;
    this.fingers[e.pointer] = point;
    this.send(const []);
    final touch = this.touch;
    if (this.fingers.length == 1) {
      this.touch = (
        start: point,
        last: point,
        zoom: this.zoom,
        from: null,
        moved: false,
      );
    } else if (touch != null && this.fingers.length == 2) {
      final [a, b] = this.fingers.values.toList();
      this.touch = (
        start: touch.start,
        last: touch.last,
        zoom: this.zoom,
        from: pinch(a, b),
        moved: true,
      );
    }
  }

  void touchMove(PointerEvent e, Size box) {
    final touch = this.touch;
    if (touch == null || !this.fingers.containsKey(e.pointer)) return;
    final point = e.localPosition;
    this.fingers[e.pointer] = point;
    final from = touch.from;
    if (from != null) {
      if (this.fingers.length < 2) return;
      final [a, b, ...] = this.fingers.values.toList();
      this.setState(
        () => this.zoom = pinched(touch.zoom, from, pinch(a, b), box),
      );
      return;
    }
    final moved = touch.moved || (point - touch.start).distance > tapSlop;
    this.touch = (
      start: touch.start,
      last: point,
      zoom: touch.zoom,
      from: null,
      moved: moved,
    );
    if (!moved) return;
    if (this.mine) {
      // The page scrolls under the finger, at the frame's scale.
      final scale = this.frame!.page.width / (box.width * this.zoom.scale);
      final delta = (touch.last - point) * scale;
      final at = this.at(touch.start, box);
      this.send([
        WheelLiveInput(
          x: at.x,
          y: at.y,
          dx: delta.dx.round(),
          dy: delta.dy.round(),
        ),
      ]);
    } else {
      final start = (mid: touch.start, apart: 1.0);
      final now = (mid: point, apart: 1.0);
      this.setState(() => this.zoom = pinched(touch.zoom, start, now, box));
    }
  }

  void touchUp(PointerEvent e, Size box, {required bool lifted}) {
    if (this.fingers.remove(e.pointer) == null || this.fingers.isNotEmpty) {
      return;
    }
    final touch = this.touch;
    this.touch = null;
    if (lifted && touch != null && !touch.moved && this.mine) {
      this.send(tap(this.at(e.localPosition, box)));
    }
  }

  // --- Keys --- //

  KeyEventResult keyEvent(FocusNode _, KeyEvent e) {
    final keyboard = HardwareKeyboard.instance;
    if (e is KeyDownEvent &&
        e.logicalKey == LogicalKeyboardKey.escape &&
        keyboard.isControlPressed &&
        keyboard.isAltPressed) {
      this.controlButton.requestFocus();
      return KeyEventResult.handled;
    }
    if (e is KeyUpEvent) {
      final down = this.held.remove(e.physicalKey);
      if (down == null) return KeyEventResult.ignored;
      this.send([up(down)]);
      return KeyEventResult.handled;
    }
    if (e is! KeyDownEvent && e is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    // An input method's keys are its own while it composes.
    if (!this.text.value.composing.isCollapsed) return KeyEventResult.ignored;
    final down = keyDown(
      e,
      ctrl: keyboard.isControlPressed,
      shift: keyboard.isShiftPressed,
      alt: keyboard.isAltPressed,
      meta: keyboard.isMetaPressed,
    );
    if (down == null) return KeyEventResult.ignored;
    this.held[e.physicalKey] = down;
    this.send([down]);
    return KeyEventResult.handled;
  }

  /// Lets go of the keys held, as the page loses them.
  void letGo() {
    final ups = this.held.values.map(up).toList();
    this.held.clear();
    if (ups.isNotEmpty) this.send(ups);
  }

  /// What the person typed with a phone's keyboard or an input method, once
  /// done; then the text stands at the sentinel again.
  void textChanged() {
    final value = this.text.value;
    if (value.text == keysSentinel || !value.composing.isCollapsed) return;
    this.text.value = const TextEditingValue(
      text: keysSentinel,
      selection: TextSelection.collapsed(offset: keysSentinel.length),
    );
    this.send(typed(value.text));
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tab = this.tab;
    final doing = this.paused
        ? "Paused"
        : this.closed != null
        ? "Closed"
        : switch (tab?.control) {
            LiveControl.mine => "You have control",
            LiveControl.other => "Another device has control",
            _ => "Watching",
          };
    final small = Fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.fgSecondary,
    );
    Widget line(Widget child) => Padding(
      padding: const EdgeInsets.fromLTRB(Space.s400, 0, Space.s400, Space.s200),
      child: child,
    );

    final head = Padding(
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
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      (tab?.title ?? "").isEmpty
                          ? "Your agent's browser"
                          : tab!.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Fonts.fontUI.copyWith(
                        fontSize: Fonts.size250,
                        fontVariations: [Fonts.weightMedium],
                      ),
                    ),
                    if (tab?.host case final host?)
                      Text(
                        host,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small,
                      ),
                  ],
                ),
              ),
            ],
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s200,
              Space.s200,
              Space.s200,
              0,
            ),
            child: Row(
              children: [
                Icon(
                  this.mine ? LxIcons.pointer : LxIcons.visibility,
                  size: 16,
                  color: p.fgSecondary,
                ),
                const SizedBox(width: Space.s100),
                Expanded(
                  child: Semantics(
                    liveRegion: true,
                    child: Text(doing, style: small),
                  ),
                ),
                if (this.mine) ...[
                  OutlinedButton.icon(
                    onPressed: this.raiseKeyboard,
                    style: smallButton,
                    icon: const Icon(LxIcons.keyboard, size: 16),
                    label: const Text("Keyboard"),
                  ),
                  const SizedBox(width: Space.s200),
                ],
                FilledButton(
                  focusNode: this.controlButton,
                  onPressed:
                      this.busy ||
                          tab == null ||
                          this.paused ||
                          this.closed != null
                      ? null
                      : () => this.take(!this.mine),
                  style: smallButton,
                  child: Text(this.mine ? "Give back control" : "Take control"),
                ),
              ],
            ),
          ),
        ],
      ),
    );

    return Scaffold(
      backgroundColor: p.background,
      body: SafeArea(
        child: Semantics(
          container: true,
          label: "Your agent's browser",
          explicitChildNodes: true,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              head,
              if (this.refused case final refused?) line(ErrorLine(refused)),
              if (tab?.waiting == true && this.closed == null)
                line(
                  Text(
                    "Your agent is waiting for you to give back the browser.",
                    style: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
                  ),
                ),
              if (this.mine && isDesktop)
                line(
                  Text(
                    "What you type goes to the page. Press $leaveKeys to "
                    "come back here.",
                    style: small,
                  ),
                ),
              Expanded(
                child: ColoredBox(
                  color: p.sunken,
                  child: LayoutBuilder(
                    builder: (context, constraints) =>
                        this.stage(context, constraints),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget stage(BuildContext context, BoxConstraints constraints) {
    final p = LxPalette.of(context);
    final width =
        (constraints.maxWidth * MediaQuery.devicePixelRatioOf(context)).round();
    if (width != this.stageWidth) {
      this.stageWidth = width;
      this.view?.resize(maxWidth: width);
    }
    final notice = Fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.fgSecondary,
    );

    if (this.closed case final closed?) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(Space.s500),
          child: ErrorLine(closed),
        ),
      );
    }
    if (this.paused) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              "Paused",
              style: Fonts.fontUI.copyWith(
                fontSize: Fonts.size250,
                fontVariations: [Fonts.weightMedium],
              ),
            ),
            const SizedBox(height: Space.s300),
            OutlinedButton.icon(
              // A pause takes the frame and the control away, and the
              // focus with them.
              autofocus: true,
              onPressed: this.goOn,
              style: smallButton,
              icon: const Icon(LxIcons.run, size: 16),
              label: const Text("Resume"),
            ),
          ],
        ),
      );
    }
    final frame = this.frame;
    if (frame == null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(Space.s500),
          child: ListenableBuilder(
            listenable: Listenable.merge([
              this.widget.store.homes,
              this.widget.store.credits,
            ]),
            builder: (context, _) => Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Spinner(size: 16),
                const SizedBox(width: Space.s300),
                Flexible(
                  child: Text(
                    liveWaitWords(
                      this.widget.store.home(this.widget.home),
                      this.widget.store.readCredit,
                    ),
                    style: notice,
                  ),
                ),
              ],
            ),
          ),
        ),
      );
    }

    // The frame, as large as fits with its shape kept.
    final scale = min(
      constraints.maxWidth / frame.page.width,
      constraints.maxHeight / frame.page.height,
    );
    final box = frame.page * scale;
    return Stack(
      children: [
        Center(
          child: SizedBox.fromSize(
            size: box,
            child: Listener(
              behavior: HitTestBehavior.opaque,
              onPointerDown: (e) => this.pointerDown(e, box),
              onPointerMove: (e) => this.pointerMove(e, box),
              onPointerHover: (e) => this.pointerMove(e, box),
              onPointerUp: (e) => this.pointerUp(e, box),
              onPointerCancel: (e) => this.pointerUp(e, box),
              onPointerSignal: (e) => this.wheel(e, box),
              onPointerPanZoomUpdate: (e) => this.trackpad(e, box),
              child: ClipRect(
                child: Transform.translate(
                  offset: this.zoom.offset,
                  child: Transform.scale(
                    scale: this.zoom.scale,
                    alignment: Alignment.topLeft,
                    child: Semantics(
                      image: true,
                      label: "The page in your agent's browser",
                      child: RawImage(image: frame.image, fit: BoxFit.fill),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        if (this.mine)
          Positioned(
            left: 0,
            bottom: 0,
            width: 1,
            height: 1,
            // The keys' focus, out of sight: a tap on it would raise a
            // phone's keyboard, which Keyboard does instead.
            child: IgnorePointer(
              child: Opacity(
                opacity: 0,
                child: Focus(
                  onKeyEvent: this.keyEvent,
                  child: Semantics(
                    label: "Type to the page",
                    child: TextField(
                      controller: this.text,
                      focusNode: this.keys,
                      // A desktop's text field lets go of the focus at a
                      // click outside it, as on the frame, which would take
                      // the keys from the page.
                      onTapOutside: (_) {},
                      autocorrect: false,
                      enableSuggestions: false,
                      enableInteractiveSelection: false,
                      showCursor: false,
                      keyboardType: TextInputType.multiline,
                      maxLines: null,
                      textInputAction: TextInputAction.newline,
                      smartDashesType: SmartDashesType.disabled,
                      smartQuotesType: SmartQuotesType.disabled,
                      decoration: const InputDecoration.collapsed(
                        hintText: null,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// Key `down` let go of, with the modifiers held now, as a browser's
/// `keyup` has them.
KeyLiveInput up(KeyLiveInput down) {
  final keyboard = HardwareKeyboard.instance;
  return KeyLiveInput(
    act: LiveKeyAct.up,
    key: down.key,
    code: down.code,
    ctrl: keyboard.isControlPressed,
    shift: keyboard.isShiftPressed,
    alt: keyboard.isAltPressed,
    meta: keyboard.isMetaPressed,
  );
}
