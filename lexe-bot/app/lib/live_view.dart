// The live view of a chat's tab in its home's browser: how the person's
// pointer, wheel, keys and fingers map to the page, and the words for its
// wait.

import 'dart:math' show max;
import 'dart:ui' show Offset, Size;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppLiveViewInterface;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ConnectingHomeState,
        CreditsView,
        HomeView,
        KeyLiveInput,
        LiveButton,
        LiveInput,
        LiveKeyAct,
        LivePointerAct,
        OfflineHomeState,
        PointerLiveInput,
        TextLiveInput,
        UnreachableHomeState,
        WakingHomeState;
import 'package:flutter/gestures.dart'
    show kMiddleMouseButton, kPrimaryMouseButton, kSecondaryMouseButton;
import 'package:flutter/services.dart'
    show
        HardwareKeyboard,
        KeyDownEvent,
        KeyEvent,
        LogicalKeyboardKey,
        PhysicalKeyboardKey;
import 'package:lexe_bot/widget/homes.dart' show unreachableWords, wakeRefused;

/// Opens the client's view of chat `chat`'s tab, with frames at most
/// `maxWidth` pixels wide. Throws a `FailedCallException` for a chat whose
/// home has no browser.
typedef OpenLiveView = AppLiveViewInterface Function(String chat, int maxWidth);

/// The keys that return the focus from the page to the view's head.
const leaveKeys = "Ctrl+Alt+Esc";

/// The most the view zooms its frame.
const maxZoom = 4.0;

/// How far a finger moves before a touch is a drag, not a tap.
const tapSlop = 8.0;

/// The longest and farthest apart two presses count as clicks in a row.
const _clicksApart = Duration(milliseconds: 500);
const _clicksNear = 4;

/// What a phone's keyboard edits: a character that stands for what is
/// already on the page, which a backspace deletes.
const keysSentinel = "\u200b";

/// A point of the page's viewport, in CSS pixels.
typedef PagePoint = ({int x, int y});

/// The view's own zoom of its frame, which the page never sees: the scale,
/// at least 1, and how far the frame's top-left corner sits from where it
/// sits fitted.
typedef Zoom = ({double scale, Offset offset});

const Zoom noZoom = (scale: 1.0, offset: Offset.zero);

/// The size of a stage, `stage`, and of its frame, `box`: as large as fits
/// in the stage's middle with the frame's shape kept.
typedef Fit = ({Size box, Size stage});

/// Where the fitted frame's top-left corner sits on the stage.
Offset boxCorner(Fit fit) => Offset(
  (fit.stage.width - fit.box.width) / 2,
  (fit.stage.height - fit.box.height) / 2,
);

/// Two fingers: the point between them, and how far apart they are.
typedef Pinch = ({Offset mid, double apart});

/// A press, for counting clicks in a row.
typedef Press = ({Duration at, PagePoint point, LiveButton button, int clicks});

/// The point of the `page`'s viewport under `local`, a point from the
/// corner of the fitted frame, `box` large, which `zoom` zooms, kept inside
/// the viewport.
PagePoint pagePoint(Offset local, Zoom zoom, Size box, Size page) {
  final content = (local - zoom.offset) / zoom.scale;
  int scale(double at, double length, double page) =>
      (at / length * page).floor().clamp(0, page.toInt() - 1);
  return (
    x: scale(content.dx, box.width, page.width),
    y: scale(content.dy, box.height, page.height),
  );
}

/// The zoom once two fingers moved from `from` to `to` on the stage of
/// `fit`, starting at `start`: the frame grows as the fingers part, up to
/// [maxZoom], and the point under them moves with them, as far as [placed]
/// lets it. One finger that moves is a pinch whose fingers stay as far
/// apart.
Zoom pinched(Zoom start, Pinch from, Pinch to, Fit fit) {
  final grown = start.scale * (from.apart > 0 ? to.apart / from.apart : 1);
  final scale = grown.clamp(1.0, maxZoom);
  final corner = boxCorner(fit);
  // The frame's point under the fingers, at its fitted size.
  final under = (from.mid - corner - start.offset) / start.scale;
  return placed(scale, to.mid - corner - under * scale, fit);
}

/// The zoom at `scale` with the frame's corner `offset` from its fitted
/// place, moved to the middle of the stage along a side where the frame is
/// shorter than the stage, and moved as little as keeps the stage covered
/// along a side where the frame is longer.
Zoom placed(double scale, Offset offset, Fit fit) {
  double along(double at, double box, double stage) {
    final grown = box * scale;
    if (grown <= stage) return (box - grown) / 2;
    final corner = (stage - box) / 2;
    return at.clamp(stage - grown - corner, -corner);
  }

  return (
    scale: scale,
    offset: Offset(
      along(offset.dx, fit.box.width, fit.stage.width),
      along(offset.dy, fit.box.height, fit.stage.height),
    ),
  );
}

/// The zoom after a double tap at `at` on the stage of `fit`. A fitted
/// frame grows to cover the stage, which on a phone held upright means the
/// stage's height, and the point under the tap stays there as far as
/// [placed] lets it. A zoomed frame goes back to fitted.
Zoom doubleTapped(Zoom zoom, Offset at, Fit fit) {
  if (zoom.scale > 1) return noZoom;
  final covers = max(
    fit.stage.width / fit.box.width,
    fit.stage.height / fit.box.height,
  );
  return pinched(zoom, (mid: at, apart: 1), (mid: at, apart: covers), fit);
}

/// Where two fingers at `a` and `b` are, as a pinch.
Pinch pinch(Offset a, Offset b) => (mid: (a + b) / 2, apart: (a - b).distance);

/// The mouse button of a press's `buttons`, or null for one beyond these.
LiveButton? liveButton(int buttons) => switch (buttons) {
  kPrimaryMouseButton => LiveButton.left,
  kMiddleMouseButton => LiveButton.middle,
  kSecondaryMouseButton => LiveButton.right,
  _ => null,
};

/// A press of `button` at `point` at time `at`, counting it as one more click
/// in a row if it follows `last` closely enough, as a double click does.
Press press(Press? last, Duration at, PagePoint point, LiveButton button) {
  final near =
      last != null &&
      last.button == button &&
      at - last.at <= _clicksApart &&
      (point.x - last.point.x).abs() <= _clicksNear &&
      (point.y - last.point.y).abs() <= _clicksNear;
  return (
    at: at,
    point: point,
    button: button,
    clicks: near ? last.clicks + 1 : 1,
  );
}

/// The pointer's `act` at `point` with `button`.
PointerLiveInput pointerAt(
  LivePointerAct act,
  PagePoint point,
  LiveButton button,
  int clicks,
) => PointerLiveInput(
  act: act,
  x: point.x,
  y: point.y,
  button: button,
  clicks: clicks,
);

/// The events of a tap at `point`: a click there with the left button.
List<LiveInput> tap(PagePoint point) => [
  for (final act in [
    LivePointerAct.move,
    LivePointerAct.down,
    LivePointerAct.up,
  ])
    pointerAt(act, point, LiveButton.left, 1),
];

/// Key `key` pressed and let go, with no modifier.
List<LiveInput> keyPress(String key) => [
  for (final act in [LiveKeyAct.down, LiveKeyAct.up])
    KeyLiveInput(
      act: act,
      key: key,
      code: key,
      ctrl: false,
      shift: false,
      alt: false,
      meta: false,
    ),
];

/// The page's key down of `event` with the modifiers held, or null for a key
/// whose character comes as text, as a phone's keyboard's and an input
/// method's do: one with a character, and none of Ctrl, Alt and Meta.
KeyLiveInput? keyDown(
  KeyEvent event, {
  required bool ctrl,
  required bool shift,
  required bool alt,
  required bool meta,
}) {
  final named = _keyNames[event.logicalKey];
  if (named == null && _printable(event) && !ctrl && !alt && !meta) {
    return null;
  }
  return _down(
    event,
    domCode(event.physicalKey),
    ctrl: ctrl,
    shift: shift,
    alt: alt,
    meta: meta,
  );
}

/// The desktop's key down of `event` with the modifiers held: a key goes by
/// its code, a character's included. Null for a key with no code, whose
/// character comes as text, as a phone's keyboard's does.
KeyLiveInput? codeKeyDown(
  KeyEvent event, {
  required bool ctrl,
  required bool shift,
  required bool alt,
  required bool meta,
}) {
  final code = domCode(event.physicalKey);
  if (code.isEmpty) return null;
  return _down(event, code, ctrl: ctrl, shift: shift, alt: alt, meta: meta);
}

/// The modifier keys held on the device now, each as its key down, for a
/// desktop whose control was just taken.
List<(PhysicalKeyboardKey, KeyLiveInput)> modifiersDown(
  HardwareKeyboard keyboard,
) => [
  for (final physical in keyboard.physicalKeysPressed)
    if (_modifiers[physical] case final logical?)
      if (codeKeyDown(
            KeyDownEvent(
              physicalKey: physical,
              logicalKey: logical,
              timeStamp: Duration.zero,
            ),
            ctrl: keyboard.isControlPressed,
            shift: keyboard.isShiftPressed,
            alt: keyboard.isAltPressed,
            meta: keyboard.isMetaPressed,
          )
          case final down?)
        (physical, down),
];

/// Whether `event` types a character.
bool _printable(KeyEvent event) =>
    event.character?.runes.every((c) => c >= 0x20) ?? false;

/// The key down of `event`, as a browser names it, with `code`.
KeyLiveInput? _down(
  KeyEvent event,
  String code, {
  required bool ctrl,
  required bool shift,
  required bool alt,
  required bool meta,
}) {
  final label = event.logicalKey.keyLabel;
  final key =
      _keyNames[event.logicalKey] ??
      (_printable(event)
          ? event.character!
          : (shift ? label : label.toLowerCase()));
  if (key.isEmpty) return null;
  return KeyLiveInput(
    act: LiveKeyAct.down,
    key: key,
    code: code,
    ctrl: ctrl,
    shift: shift,
    alt: alt,
    meta: meta,
  );
}

/// The events of a phone keyboard's change of the view's text from
/// [keysSentinel] to `text`: a backspace if it lost the sentinel, then its
/// new text, with each line break as Enter.
List<LiveInput> typed(String text) {
  final kept = text.startsWith(keysSentinel);
  final added = kept ? text.substring(keysSentinel.length) : text;
  final lines = added.split("\n");
  return [
    if (!kept) ...keyPress("Backspace"),
    for (final (index, line) in lines.indexed) ...[
      if (index > 0) ...keyPress("Enter"),
      if (line.isNotEmpty) TextLiveInput(text: line),
    ],
  ];
}

/// What the view waits for before its first frame, in words, with the
/// account's `credits`: `home` to wake or come back, else the browser to
/// open.
String liveWaitWords(HomeView? home, CreditsView? credits) {
  final name = home?.name;
  return switch (home?.state) {
    AsleepHomeState() when wakeRefused(home!, credits) =>
      "$name is asleep. ${credits?.whyOutMessage ?? ""}".trim(),
    AsleepHomeState() || WakingHomeState() =>
      "$name is waking. The browser shows once $name is awake.",
    ConnectingHomeState() => "Connecting to $name…",
    UnreachableHomeState() => unreachableWords(home)!,
    OfflineHomeState() =>
      "$name is offline. The browser shows once $name is back.",
    _ => "Opening the browser…",
  };
}

/// A key's code as a browser's keyboard event names it, as "KeyA", by its
/// USB HID usage; empty for one this view doesn't name.
String domCode(PhysicalKeyboardKey key) {
  final usage = key.usbHidUsage;
  const letters = 0x00070004;
  const digits = 0x0007001e;
  if (usage >= letters && usage < letters + 26) {
    return "Key${String.fromCharCode(0x41 + usage - letters)}";
  }
  if (usage >= digits && usage < digits + 10) {
    return "Digit${(usage - digits + 1) % 10}";
  }
  return _codes[key] ?? "";
}

/// The keys named by a browser's keyboard event, by their logical key.
final _keyNames = <LogicalKeyboardKey, String>{
  LogicalKeyboardKey.enter: "Enter",
  LogicalKeyboardKey.numpadEnter: "Enter",
  LogicalKeyboardKey.escape: "Escape",
  LogicalKeyboardKey.backspace: "Backspace",
  LogicalKeyboardKey.tab: "Tab",
  LogicalKeyboardKey.delete: "Delete",
  LogicalKeyboardKey.insert: "Insert",
  LogicalKeyboardKey.home: "Home",
  LogicalKeyboardKey.end: "End",
  LogicalKeyboardKey.pageUp: "PageUp",
  LogicalKeyboardKey.pageDown: "PageDown",
  LogicalKeyboardKey.arrowLeft: "ArrowLeft",
  LogicalKeyboardKey.arrowRight: "ArrowRight",
  LogicalKeyboardKey.arrowUp: "ArrowUp",
  LogicalKeyboardKey.arrowDown: "ArrowDown",
  LogicalKeyboardKey.shiftLeft: "Shift",
  LogicalKeyboardKey.shiftRight: "Shift",
  LogicalKeyboardKey.controlLeft: "Control",
  LogicalKeyboardKey.controlRight: "Control",
  LogicalKeyboardKey.altLeft: "Alt",
  LogicalKeyboardKey.altRight: "Alt",
  LogicalKeyboardKey.metaLeft: "Meta",
  LogicalKeyboardKey.metaRight: "Meta",
  LogicalKeyboardKey.capsLock: "CapsLock",
  LogicalKeyboardKey.f1: "F1",
  LogicalKeyboardKey.f2: "F2",
  LogicalKeyboardKey.f3: "F3",
  LogicalKeyboardKey.f4: "F4",
  LogicalKeyboardKey.f5: "F5",
  LogicalKeyboardKey.f6: "F6",
  LogicalKeyboardKey.f7: "F7",
  LogicalKeyboardKey.f8: "F8",
  LogicalKeyboardKey.f9: "F9",
  LogicalKeyboardKey.f10: "F10",
  LogicalKeyboardKey.f11: "F11",
  LogicalKeyboardKey.f12: "F12",
};

/// The modifier keys, which a desktop hears as held when its control is
/// taken.
final _modifiers = {
  PhysicalKeyboardKey.shiftLeft: LogicalKeyboardKey.shiftLeft,
  PhysicalKeyboardKey.shiftRight: LogicalKeyboardKey.shiftRight,
  PhysicalKeyboardKey.controlLeft: LogicalKeyboardKey.controlLeft,
  PhysicalKeyboardKey.controlRight: LogicalKeyboardKey.controlRight,
  PhysicalKeyboardKey.altLeft: LogicalKeyboardKey.altLeft,
  PhysicalKeyboardKey.altRight: LogicalKeyboardKey.altRight,
  PhysicalKeyboardKey.metaLeft: LogicalKeyboardKey.metaLeft,
  PhysicalKeyboardKey.metaRight: LogicalKeyboardKey.metaRight,
};

/// The codes of the keys that are neither letters nor digits.
final _codes = <PhysicalKeyboardKey, String>{
  PhysicalKeyboardKey.enter: "Enter",
  PhysicalKeyboardKey.numpadEnter: "NumpadEnter",
  PhysicalKeyboardKey.escape: "Escape",
  PhysicalKeyboardKey.backspace: "Backspace",
  PhysicalKeyboardKey.tab: "Tab",
  PhysicalKeyboardKey.space: "Space",
  PhysicalKeyboardKey.minus: "Minus",
  PhysicalKeyboardKey.equal: "Equal",
  PhysicalKeyboardKey.bracketLeft: "BracketLeft",
  PhysicalKeyboardKey.bracketRight: "BracketRight",
  PhysicalKeyboardKey.backslash: "Backslash",
  PhysicalKeyboardKey.semicolon: "Semicolon",
  PhysicalKeyboardKey.quote: "Quote",
  PhysicalKeyboardKey.backquote: "Backquote",
  PhysicalKeyboardKey.comma: "Comma",
  PhysicalKeyboardKey.period: "Period",
  PhysicalKeyboardKey.slash: "Slash",
  PhysicalKeyboardKey.capsLock: "CapsLock",
  PhysicalKeyboardKey.insert: "Insert",
  PhysicalKeyboardKey.delete: "Delete",
  PhysicalKeyboardKey.home: "Home",
  PhysicalKeyboardKey.end: "End",
  PhysicalKeyboardKey.pageUp: "PageUp",
  PhysicalKeyboardKey.pageDown: "PageDown",
  PhysicalKeyboardKey.arrowLeft: "ArrowLeft",
  PhysicalKeyboardKey.arrowRight: "ArrowRight",
  PhysicalKeyboardKey.arrowUp: "ArrowUp",
  PhysicalKeyboardKey.arrowDown: "ArrowDown",
  PhysicalKeyboardKey.shiftLeft: "ShiftLeft",
  PhysicalKeyboardKey.shiftRight: "ShiftRight",
  PhysicalKeyboardKey.controlLeft: "ControlLeft",
  PhysicalKeyboardKey.controlRight: "ControlRight",
  PhysicalKeyboardKey.altLeft: "AltLeft",
  PhysicalKeyboardKey.altRight: "AltRight",
  PhysicalKeyboardKey.metaLeft: "MetaLeft",
  PhysicalKeyboardKey.metaRight: "MetaRight",
  PhysicalKeyboardKey.f1: "F1",
  PhysicalKeyboardKey.f2: "F2",
  PhysicalKeyboardKey.f3: "F3",
  PhysicalKeyboardKey.f4: "F4",
  PhysicalKeyboardKey.f5: "F5",
  PhysicalKeyboardKey.f6: "F6",
  PhysicalKeyboardKey.f7: "F7",
  PhysicalKeyboardKey.f8: "F8",
  PhysicalKeyboardKey.f9: "F9",
  PhysicalKeyboardKey.f10: "F10",
  PhysicalKeyboardKey.f11: "F11",
  PhysicalKeyboardKey.f12: "F12",
};
