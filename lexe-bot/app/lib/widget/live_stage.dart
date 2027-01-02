// The stage of a live view: a remote screen's frame, which the person zooms
// here, and which takes their mouse, wheel, keys and fingers.

import 'dart:async' show unawaited;
import 'dart:math' show min;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        KeyLiveInput,
        LiveButton,
        LiveInput,
        LiveKeyAct,
        LivePointerAct,
        WheelLiveInput;
import 'package:flutter/gestures.dart'
    show
        PointerDeviceKind,
        PointerDownEvent,
        PointerEvent,
        PointerPanZoomUpdateEvent,
        PointerScrollEvent,
        PointerSignalEvent,
        PointerUpEvent,
        kDoubleTapSlop,
        kDoubleTapTimeout;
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
        Fit,
        PagePoint,
        Pinch,
        Press,
        Zoom,
        boxCorner,
        codeKeyDown,
        doubleTapped,
        keyDown,
        keysSentinel,
        liveButton,
        modifiersDown,
        noZoom,
        pagePoint,
        pinch,
        pinched,
        pointerAt,
        press,
        tap,
        tapSlop,
        typed;
import 'package:lexe_bot/widget/components.dart' show isDesktop;

/// A frame, decoded, and the remote screen's size, which it shows.
typedef StageFrame = ({ui.Image image, Size page});

/// The stage's keys, which its owner focuses: their focus, and the text
/// that a phone's keyboard edits.
class StageKeys {
  final focus = FocusNode();
  final text = TextEditingController(text: keysSentinel);

  /// Raises the device's keyboard, whose text goes to the screen.
  void raise() {
    if (!this.focus.hasFocus) return this.focus.requestFocus();
    // The keys keep the focus once their keyboard is put away.
    unawaited(SystemChannels.textInput.invokeMethod<void>("TextInput.show"));
  }

  void dispose() {
    this.focus.dispose();
    this.text.dispose();
  }
}

/// The fingers' touch: when and where it started, where it was last, the
/// zoom then, the pinch since a second finger came, and whether it moved.
typedef _Touch = ({
  Duration at,
  Offset start,
  Offset last,
  Zoom zoom,
  Pinch? from,
  bool moved,
});

/// The stage of a live view: `frame`, as large as fits, or `cover` in its
/// place. It is hidden while the app is, as `onHidden` hears.
///
/// In `control`, the mouse and the keys go to `onInput`, and a typed
/// character comes as text, as a phone's keyboard's and an input method's
/// do. By touch, a tap clicks and one finger scrolls. Two fingers zoom the
/// frame here and send nothing, and the zoomed frame can fill the whole
/// stage. Watching, one finger moves the zoomed frame, and a double tap
/// zooms the frame to cover the stage or back to fitted. Watching, input
/// goes to `onInput` as none, so that the person still counts as there.
///
/// With `keysByCode`, as a desktop takes them, a key goes by its code, a
/// character's included, and only a phone's keyboard and an input method
/// type text. The modifiers held as control starts go down then.
class LiveStage extends StatefulWidget {
  const LiveStage({
    super.key,
    required this.frame,
    required this.cover,
    required this.control,
    this.keysByCode = false,
    required this.keys,
    required this.onInput,
    required this.onLeave,
    required this.onHidden,
    required this.label,
    required this.typeLabel,
  });

  final StageFrame? frame;

  /// What shows in the frame's place, such as a wait: none to show the
  /// frame.
  final Widget? cover;
  final bool control;
  final bool keysByCode;
  final StageKeys keys;
  final void Function(List<LiveInput> events) onInput;

  /// The person pressed `leaveKeys` to take the focus from the screen.
  final VoidCallback onLeave;
  final void Function(bool hidden) onHidden;

  /// What the frame shows, and what the keys type to, for a screen reader.
  final String label;
  final String typeLabel;

  @override
  State<LiveStage> createState() => _LiveStageState();
}

class _LiveStageState extends State<LiveStage> {
  Zoom zoom = noZoom;

  late final AppLifecycleListener lifecycle;

  /// The keys down on the screen, to let go of when it loses them.
  final held = <PhysicalKeyboardKey, KeyLiveInput>{};

  /// The mouse button down on the screen, and the last press, for its
  /// clicks.
  Press? pressed;
  Press? lastPress;

  /// The fingers on the stage, and the touch they make.
  final fingers = <int, Offset>{};
  _Touch? touch;

  /// When and where the last tap watching ended, for a double tap.
  ({Duration at, Offset point})? lastTap;

  StageKeys get keys => this.widget.keys;

  @override
  void initState() {
    super.initState();
    this.lifecycle = AppLifecycleListener(onStateChange: this.lifecycleChanged);
    this.keys.text.addListener(this.textChanged);
    this.keys.focus.addListener(this.focusChanged);
    if (this.widget.control) this.controlStarts();
  }

  @override
  void didUpdateWidget(LiveStage old) {
    super.didUpdateWidget(old);
    if (this.widget.control && !old.control) this.controlStarts();
    // The screen lets go of what was held as its control ends, and a word
    // half typed is dropped.
    if (old.control && !this.widget.control) {
      this.held.clear();
      this.keys.text.text = keysSentinel;
    }
    if (this.widget.frame == null) {
      this.pressed = null;
      this.touch = null;
      this.fingers.clear();
    }
  }

  @override
  void dispose() {
    this.lifecycle.dispose();
    this.keys.text.removeListener(this.textChanged);
    this.keys.focus.removeListener(this.focusChanged);
    super.dispose();
  }

  void lifecycleChanged(AppLifecycleState state) {
    final hidden = switch (state) {
      AppLifecycleState.resumed => false,
      AppLifecycleState.hidden ||
      AppLifecycleState.paused ||
      AppLifecycleState.detached => true,
      AppLifecycleState.inactive => null,
    };
    if (hidden != null) this.widget.onHidden(hidden);
  }

  /// Presses the modifiers held, by their codes, and gives the keys the
  /// focus once control shows: a keyboard's person types to the screen
  /// next, and a phone's taps first.
  void controlStarts() {
    if (this.widget.keysByCode) {
      final downs = modifiersDown(HardwareKeyboard.instance);
      for (final (physical, down) in downs) {
        this.held[physical] = down;
      }
      if (downs.isNotEmpty) this.send([for (final (_, down) in downs) down]);
    }
    if (!isDesktop) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) this.keys.focus.requestFocus();
    });
  }

  void focusChanged() {
    if (!this.keys.focus.hasFocus) this.letGo();
  }

  /// Hands `onInput` `events` in control, and none watching.
  void send(List<LiveInput> events) =>
      this.widget.onInput(this.widget.control ? events : const []);

  /// Where the frame shows on the stage of `fit`, as zoomed.
  Rect shown(Fit fit) =>
      (boxCorner(fit) + this.zoom.offset) & (fit.box * this.zoom.scale);

  /// The screen's point under `local`, a point of the stage of `fit`.
  PagePoint at(Offset local, Fit fit) => pagePoint(
    local - boxCorner(fit),
    this.zoom,
    fit.box,
    this.widget.frame!.page,
  );

  // --- The mouse, the pen and the trackpad --- //

  void pointerDown(PointerDownEvent e, Fit fit) {
    if (e.kind == PointerDeviceKind.touch) return this.touchDown(e);
    final button = liveButton(e.buttons);
    if (button == null || !this.shown(fit).contains(e.localPosition)) return;
    if (this.widget.control) this.keys.focus.requestFocus();
    final last = press(
      this.lastPress,
      e.timeStamp,
      this.at(e.localPosition, fit),
      button,
    );
    this.lastPress = this.pressed = last;
    this.send([
      pointerAt(LivePointerAct.down, last.point, button, last.clicks),
    ]);
  }

  void pointerMove(PointerEvent e, Fit fit) {
    if (e.kind == PointerDeviceKind.touch) return this.touchMove(e, fit);
    // A drag that started on the frame goes on past the frame's edge.
    final pressed = this.pressed;
    if (pressed == null && !this.shown(fit).contains(e.localPosition)) return;
    final button = pressed?.button ?? LiveButton.left;
    final point = this.at(e.localPosition, fit);
    this.send([pointerAt(LivePointerAct.move, point, button, 0)]);
  }

  void pointerUp(PointerEvent e, Fit fit) {
    if (e.kind == PointerDeviceKind.touch) {
      return this.touchUp(e, fit, lifted: e is PointerUpEvent);
    }
    final pressed = this.pressed;
    if (pressed == null) return;
    this.pressed = null;
    final point = this.at(e.localPosition, fit);
    this.send([
      pointerAt(LivePointerAct.up, point, pressed.button, pressed.clicks),
    ]);
  }

  void wheel(PointerSignalEvent e, Fit fit) {
    if (e is! PointerScrollEvent ||
        !this.shown(fit).contains(e.localPosition)) {
      return;
    }
    final point = this.at(e.localPosition, fit);
    this.send([
      WheelLiveInput(
        x: point.x,
        y: point.y,
        dx: e.scrollDelta.dx.round(),
        dy: e.scrollDelta.dy.round(),
      ),
    ]);
  }

  /// Two fingers on a trackpad scroll the screen.
  void trackpad(PointerPanZoomUpdateEvent e, Fit fit) {
    if (!this.shown(fit).contains(e.localPosition)) return;
    final point = this.at(e.localPosition, fit);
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
        at: e.timeStamp,
        start: point,
        last: point,
        zoom: this.zoom,
        from: null,
        moved: false,
      );
    } else if (touch != null && this.fingers.length == 2) {
      final [a, b] = this.fingers.values.toList();
      this.touch = (
        at: touch.at,
        start: touch.start,
        last: touch.last,
        zoom: this.zoom,
        from: pinch(a, b),
        moved: true,
      );
    }
  }

  void touchMove(PointerEvent e, Fit fit) {
    final touch = this.touch;
    if (touch == null || !this.fingers.containsKey(e.pointer)) return;
    final point = e.localPosition;
    this.fingers[e.pointer] = point;
    final from = touch.from;
    if (from != null) {
      if (this.fingers.length < 2) return;
      final [a, b, ...] = this.fingers.values.toList();
      this.setState(
        () => this.zoom = pinched(touch.zoom, from, pinch(a, b), fit),
      );
      return;
    }
    final moved = touch.moved || (point - touch.start).distance > tapSlop;
    this.touch = (
      at: touch.at,
      start: touch.start,
      last: point,
      zoom: touch.zoom,
      from: null,
      moved: moved,
    );
    if (!moved) return;
    if (this.widget.control) {
      // The screen scrolls under a finger that started on the frame, at the
      // frame's scale.
      if (!this.shown(fit).contains(touch.start)) return;
      final page = this.widget.frame!.page;
      final scale = page.width / (fit.box.width * this.zoom.scale);
      final delta = (touch.last - point) * scale;
      final at = this.at(touch.start, fit);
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
      this.setState(() => this.zoom = pinched(touch.zoom, start, now, fit));
    }
  }

  void touchUp(PointerEvent e, Fit fit, {required bool lifted}) {
    if (this.fingers.remove(e.pointer) == null || this.fingers.isNotEmpty) {
      return;
    }
    final touch = this.touch;
    this.touch = null;
    if (!lifted || touch == null || touch.moved) return;
    final point = e.localPosition;
    // In control, a tap on the frame goes to the page, so a double tap goes
    // as two taps.
    if (this.widget.control) {
      if (this.shown(fit).contains(point)) this.send(tap(this.at(point, fit)));
      return;
    }
    final last = this.lastTap;
    if (last != null &&
        touch.at - last.at <= kDoubleTapTimeout &&
        (point - last.point).distance <= kDoubleTapSlop) {
      this.lastTap = null;
      this.setState(() => this.zoom = doubleTapped(this.zoom, point, fit));
    } else {
      this.lastTap = (at: e.timeStamp, point: point);
    }
  }

  // --- Keys --- //

  KeyEventResult keyEvent(FocusNode _, KeyEvent e) {
    final keyboard = HardwareKeyboard.instance;
    if (e is KeyDownEvent &&
        e.logicalKey == LogicalKeyboardKey.escape &&
        keyboard.isControlPressed &&
        keyboard.isAltPressed) {
      this.widget.onLeave();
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
    if (!this.keys.text.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    final down = (this.widget.keysByCode ? codeKeyDown : keyDown)(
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

  /// Lets go of the keys held, as the screen loses them.
  void letGo() {
    final ups = this.held.values.map(up).toList();
    this.held.clear();
    if (ups.isNotEmpty) this.send(ups);
  }

  /// What the person typed with a phone's keyboard or an input method, once
  /// done; then the text stands at the sentinel again.
  void textChanged() {
    final text = this.keys.text;
    final value = text.value;
    if (value.text == keysSentinel || !value.composing.isCollapsed) return;
    text.value = const TextEditingValue(
      text: keysSentinel,
      selection: TextSelection.collapsed(offset: keysSentinel.length),
    );
    this.send(typed(value.text));
  }

  @override
  Widget build(BuildContext context) {
    final frame = this.widget.frame;
    final cover = this.widget.cover;
    if (cover != null || frame == null) return cover ?? const SizedBox();
    return LayoutBuilder(
      builder: (context, constraints) => this.stage(frame, constraints),
    );
  }

  Widget stage(StageFrame frame, BoxConstraints constraints) {
    // The frame, as large as fits with its shape kept, in the middle of the
    // stage.
    final stage = constraints.biggest;
    final scale = min(
      stage.width / frame.page.width,
      stage.height / frame.page.height,
    );
    final Fit fit = (box: frame.page * scale, stage: stage);
    // A pointer that went down on the frame is heard until it goes up, the
    // frame gone or not.
    void Function(E) onFrame<E>(void Function(E, Fit) hear) => (e) {
      if (this.widget.frame != null) hear(e, fit);
    };
    return Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: onFrame(this.pointerDown),
      onPointerMove: onFrame(this.pointerMove),
      onPointerHover: onFrame(this.pointerMove),
      onPointerUp: onFrame(this.pointerUp),
      onPointerCancel: onFrame(this.pointerUp),
      onPointerSignal: onFrame(this.wheel),
      onPointerPanZoomUpdate: onFrame(this.trackpad),
      // The stage clips a zoomed frame at the stage's edges.
      child: Stack(
        clipBehavior: Clip.hardEdge,
        children: [
          Positioned.fromRect(
            rect: this.shown(fit),
            child: Semantics(
              image: true,
              label: this.widget.label,
              child: RawImage(image: frame.image, fit: BoxFit.fill),
            ),
          ),
          if (this.widget.control)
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
                      label: this.widget.typeLabel,
                      child: TextField(
                        controller: this.keys.text,
                        focusNode: this.keys.focus,
                        // A desktop's text field lets go of the focus at a
                        // click outside it, as on the frame, which would take
                        // the keys from the screen.
                        onTapOutside: (_) {},
                        autocorrect: false,
                        enableSuggestions: false,
                        // What the person types may be a secret of the page.
                        enableIMEPersonalizedLearning: false,
                        autofillHints: null,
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
      ),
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
