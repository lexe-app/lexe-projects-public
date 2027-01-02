// The live view of a chat's tab: how the person's pointer, keys and fingers
// map to the page, and the page over a scripted view, watching, in control,
// paused and closed; the hand-over's card; "Watch" on a browser call; and
// "Browser" in its chat's header.

import 'dart:async' show Completer;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppLiveViewInterface, FailedCallException, LiveViewNext;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweredQuestionState,
        ChatView,
        ChatsUpdate,
        ClosedLiveViewEvent,
        ErrorKind,
        ErrorView,
        FrameLiveViewEvent,
        HandOverBlockContent,
        KeyLiveInput,
        LiveButton,
        LiveControl,
        LiveInput,
        LiveKeyAct,
        LivePointerAct,
        LiveViewEvent,
        LiveViewState,
        PausedLiveViewEvent,
        PointerLiveInput,
        QuestionState,
        RunView,
        SessionUpdate,
        SignedOutSessionView,
        StateLiveViewEvent,
        TextLiveInput,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        Update,
        WaitingQuestionState,
        WakeStep,
        WakingHomeState,
        WheelLiveInput;
import 'package:flutter/gestures.dart'
    show
        PointerDeviceKind,
        PointerScrollEvent,
        kPrimaryMouseButton,
        kSecondaryMouseButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show KeyDownEvent, LogicalKeyboardKey, PhysicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/live_view.dart'
    show
        Fit,
        boxCorner,
        doubleTapped,
        keyDown,
        keysSentinel,
        liveButton,
        liveWaitWords,
        noZoom,
        pagePoint,
        pinch,
        pinched,
        press,
        tap,
        typed;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/route/live_view.dart' show LiveViewPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart'
    show BlockActions, HandOverCard, ToolCallCard;
import 'package:lexe_bot/widget/live_stage.dart' show LiveStage;

import 'fixtures.dart';

const page = Size(1280, 800);

/// A view of the tab whose events the test tells, and what it was asked.
class ScriptedView implements AppLiveViewInterface {
  final List<LiveViewEvent> told = [];
  final List<Completer<LiveViewNext>> waiting = [];
  final List<List<LiveInput>> sent = [];
  final List<String> calls = [];

  /// What a take of control answers: by default, done.
  Future<void> Function() answerTake = () async {};

  void tell(LiveViewEvent event) {
    if (this.waiting.isNotEmpty) {
      this.waiting.removeAt(0).complete(LiveViewNext(event: event));
    } else {
      this.told.add(event);
    }
  }

  @override
  Future<LiveViewNext> next() async {
    if (this.told.isNotEmpty) {
      return LiveViewNext(event: this.told.removeAt(0));
    }
    final next = Completer<LiveViewNext>();
    this.waiting.add(next);
    return next.future;
  }

  @override
  Future<void> takeControl() {
    this.calls.add("take");
    return this.answerTake();
  }

  @override
  Future<void> giveBack() async => this.calls.add("give back");

  @override
  void input({required List<LiveInput> events}) => this.sent.add(events);

  @override
  void setHidden({required bool hidden}) => this.calls.add("hidden $hidden");

  @override
  void goOn() => this.calls.add("go on");

  @override
  void resize({required int maxWidth}) {}

  @override
  void close() => this.calls.add("close");
}

LiveViewState tabState({
  LiveControl control = LiveControl.none,
  bool waiting = false,
}) => LiveViewState(
  host: "shop.example",
  title: "Sign in · Shop",
  control: control,
  waiting: waiting,
);

LiveViewEvent frame(LiveViewState view) => FrameLiveViewEvent(
  data: Uint8List(4),
  width: page.width.toInt(),
  height: page.height.toInt(),
  view: view,
);

/// The page over a scripted view, as `control` asks, at 640 by 800, whose
/// frames decode to `image`. It is chat "a"'s, of `t`'s store.
Future<ScriptedView> pumpView(
  WidgetTester tester, {
  bool control = false,
  TestStore? t,
}) async {
  final image = (await tester.runAsync(
    () => createTestImage(width: 4, height: 2, cache: false),
  ))!;
  addTearDown(image.dispose);
  final script = ScriptedView();
  final store = (t ?? (TestStore()..signIn())).store;
  tester.view.physicalSize = const Size(640, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Builder(
        builder: (context) => Scaffold(
          body: Center(
            child: TextButton(
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => LiveViewPage(
                    open: (chat, maxWidth) => script,
                    store: store,
                    chat: "a",
                    home: "cloud",
                    control: control,
                    decode: (_) async => image.clone(),
                  ),
                ),
              ),
              child: const Text("Open"),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open"));
  // The wait's spinner never settles: pump past the route's transition.
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  return script;
}

/// Tells `event`, then shows what follows.
Future<void> tell(
  WidgetTester tester,
  ScriptedView script,
  LiveViewEvent e,
) async {
  script.tell(e);
  await tester.pump();
  await tester.pump();
}

/// The frame's box on the screen.
Rect frameBox(WidgetTester tester) => tester.getRect(find.byType(RawImage));

String? doing(WidgetTester tester) {
  for (final words in [
    "Watching",
    "You have control",
    "Another device has control",
    "Paused",
    "Closed",
  ]) {
    if (find.text(words).evaluate().isNotEmpty) return words;
  }
  return null;
}

KeyLiveInput keyed(
  LiveKeyAct act,
  String key,
  String code, {
  bool ctrl = false,
}) => KeyLiveInput(
  act: act,
  key: key,
  code: code,
  ctrl: ctrl,
  shift: false,
  alt: false,
  meta: false,
);

void main() {
  group("the point under a pointer", () {
    test("is the viewport's, at two sizes of the frame", () {
      expect(
        pagePoint(const Offset(320, 200), noZoom, const Size(640, 400), page),
        (x: 640, y: 400),
      );
      expect(
        pagePoint(const Offset(160, 100), noZoom, const Size(320, 200), page),
        (x: 640, y: 400),
      );
      expect(
        pagePoint(const Offset(-5, 900), noZoom, const Size(320, 200), page),
        (x: 0, y: 799),
      );
    });

    test("is the viewport's when zoomed", () {
      const box = Size(640, 400);
      final zoom = pinched(
        noZoom,
        pinch(const Offset(270, 200), const Offset(370, 200)),
        pinch(const Offset(220, 200), const Offset(420, 200)),
        (box: box, stage: box),
      );
      expect(zoom, (scale: 2.0, offset: const Offset(-320, -200)));
      expect(pagePoint(const Offset(320, 200), zoom, box, page), (
        x: 640,
        y: 400,
      ));
      expect(pagePoint(Offset.zero, zoom, box, page), (x: 320, y: 200));
    });
  });

  group("the view's zoom", () {
    // A stage that its frame fills, and a phone's, twice as tall as wide.
    const Fit filled = (box: Size(640, 400), stage: Size(640, 400));
    const Fit upright = (box: Size(400, 250), stage: Size(400, 800));
    ({Offset mid, double apart}) at(double x, double y, [double apart = 1]) =>
        (mid: Offset(x, y), apart: apart);

    test("grows as two fingers part, from 1 to 4 times", () {
      expect(pinched(noZoom, at(0, 0, 100), at(0, 0, 1000), filled).scale, 4);
      expect(pinched(noZoom, at(0, 0, 100), at(0, 0, 50), filled), noZoom);
    });

    test("moves with one finger, the frame always covering the stage", () {
      const zoom = (scale: 2.0, offset: Offset(-320, -200));
      expect(pinched(zoom, at(300, 200), at(400, 150), filled), (
        scale: 2.0,
        offset: const Offset(-220, -250),
      ));
      expect(pinched(zoom, at(0, 0), at(5000, -5000), filled), (
        scale: 2.0,
        offset: const Offset(0, -400),
      ));
    });

    test("grows into the stage, staying in its middle along a side shorter "
        "than the stage", () {
      // At twice its size the frame is 800 by 500, so it reaches past the
      // stage's sides and sits in the middle of the stage's height, 150 from
      // the top.
      final zoom = pinched(
        noZoom,
        at(200, 400, 100),
        at(200, 400, 200),
        upright,
      );
      expect(zoom, (scale: 2.0, offset: const Offset(-200, -125)));
      expect(boxCorner(upright) + zoom.offset, const Offset(-200, 150));
      expect(pinched(zoom, at(200, 400), at(200, 0), upright).offset.dy, -125);
    });

    test("a double tap grows the frame to the stage's height about the tap, "
        "and another fits it again", () {
      final zoom = doubleTapped(noZoom, const Offset(100, 400), upright);
      expect(upright.box.height * zoom.scale, moreOrLessEquals(800));
      // The frame's corner is at the stage's top, and the point tapped, 100
      // across a fitted frame, is 320 across one 3.2 times as large.
      final corner = boxCorner(upright) + zoom.offset;
      expect(
        [corner.dx, corner.dy],
        [moreOrLessEquals(-220), moreOrLessEquals(0)],
      );
      expect(doubleTapped(zoom, const Offset(100, 400), upright), noZoom);
    });
  });

  group("the person's input", () {
    test("counts clicks in a row of one button, close in time and place", () {
      const ms = Duration(milliseconds: 1);
      final first = press(null, ms * 1000, (x: 5, y: 5), LiveButton.left);
      final second = press(first, ms * 1200, (x: 7, y: 4), LiveButton.left);
      expect([first.clicks, second.clicks], [1, 2]);
      expect(
        press(second, ms * 1300, (x: 7, y: 4), LiveButton.right).clicks,
        1,
      );
      expect(press(second, ms * 1800, (x: 7, y: 4), LiveButton.left).clicks, 1);
      expect(
        press(second, ms * 1300, (x: 20, y: 4), LiveButton.left).clicks,
        1,
      );
      expect(liveButton(kPrimaryMouseButton), LiveButton.left);
      expect(liveButton(kSecondaryMouseButton), LiveButton.right);
    });

    test("sends a key as a browser names it, and a character as text", () {
      KeyDownEvent down(
        PhysicalKeyboardKey physical,
        LogicalKeyboardKey logical, [
        String? character,
      ]) => KeyDownEvent(
        physicalKey: physical,
        logicalKey: logical,
        character: character,
        timeStamp: Duration.zero,
      );
      final a = down(PhysicalKeyboardKey.keyA, LogicalKeyboardKey.keyA, "a");
      expect(
        keyDown(a, ctrl: false, shift: false, alt: false, meta: false),
        isNull,
      );
      expect(
        keyDown(a, ctrl: true, shift: false, alt: false, meta: false),
        keyed(LiveKeyAct.down, "a", "KeyA", ctrl: true),
      );
      final enter = down(PhysicalKeyboardKey.enter, LogicalKeyboardKey.enter);
      expect(
        keyDown(enter, ctrl: false, shift: false, alt: false, meta: false),
        keyed(LiveKeyAct.down, "Enter", "Enter"),
      );
      final seven = down(
        PhysicalKeyboardKey.digit7,
        LogicalKeyboardKey.digit7,
        "7",
      );
      expect(
        keyDown(seven, ctrl: false, shift: false, alt: true, meta: false)?.code,
        "Digit7",
      );
    });

    test("takes a phone keyboard's text, backspace and enter", () {
      expect(typed("${keysSentinel}hi"), [const TextLiveInput(text: "hi")]);
      expect(typed(""), [
        keyed(LiveKeyAct.down, "Backspace", "Backspace"),
        keyed(LiveKeyAct.up, "Backspace", "Backspace"),
      ]);
      expect(typed("$keysSentinel\n"), [
        keyed(LiveKeyAct.down, "Enter", "Enter"),
        keyed(LiveKeyAct.up, "Enter", "Enter"),
      ]);
    });

    test("taps as a left click", () {
      expect(tap((x: 3, y: 4)), [
        for (final act in [
          LivePointerAct.move,
          LivePointerAct.down,
          LivePointerAct.up,
        ])
          PointerLiveInput(
            act: act,
            x: 3,
            y: 4,
            button: LiveButton.left,
            clicks: 1,
          ),
      ]);
    });

    test("waits for the home's waking, then the browser's opening", () {
      final cloud = homes.first;
      expect(
        liveWaitWords(cloud, null),
        "Cloud is waking. The browser shows once Cloud is awake.",
      );
      final waking = cloudIn(
        const WakingHomeState(step: WakeStep.starting),
      ).first;
      expect(
        liveWaitWords(waking, null),
        "Cloud is waking. The browser shows once Cloud is awake.",
      );
      expect(liveWaitWords(homes.last, null), "Opening the browser…");
    });
  });

  group("the live view", () {
    testWidgets("watches: names the page, draws each frame, sends nothing", (
      tester,
    ) async {
      final script = await pumpView(tester);
      expect(
        find.text("Cloud is waking. The browser shows once Cloud is awake."),
        findsOne,
      );
      expect(script.calls, isEmpty);
      await tell(tester, script, frame(tabState()));
      expect(find.text("Sign in · Shop"), findsOne);
      expect(find.text("shop.example"), findsOne);
      expect(doing(tester), "Watching");
      expect(find.byType(RawImage), findsOne);

      await tester.tapAt(frameBox(tester).center);
      expect(script.sent, everyElement(isEmpty));
      expect(find.byType(TextField), findsNothing);
    });

    testWidgets(
      "in control, sends the mouse, the wheel and the keys",
      (tester) async {
        final script = await pumpView(tester);
        await tell(tester, script, frame(tabState()));
        await tester.tap(find.text("Take control"));
        await tester.pump();
        expect(script.calls, contains("take"));
        await tell(
          tester,
          script,
          StateLiveViewEvent(view: tabState(control: LiveControl.mine)),
        );
        await tester.pump();
        expect(doing(tester), "You have control");
        expect(find.text("Give back control"), findsOne);
        expect(
          find.textContaining("Press Ctrl+Alt+Esc to come back"),
          findsOne,
        );

        // The frame fills the box's width, half the page's.
        final box = frameBox(tester);
        expect(box.width, 640);
        final middle = box.topLeft + Offset(box.width / 2, box.height / 2);
        final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
        await mouse.addPointer(location: box.topLeft);
        script.sent.clear();
        await mouse.down(middle);
        await mouse.up();
        await mouse.down(middle);
        await mouse.up();
        await mouse.moveTo(box.topLeft);
        await tester.sendEventToBinding(
          PointerScrollEvent(
            kind: PointerDeviceKind.mouse,
            position: middle,
            scrollDelta: const Offset(0, 48),
          ),
        );
        PointerLiveInput pointer(LivePointerAct act, int clicks) =>
            PointerLiveInput(
              act: act,
              x: 640,
              y: 400,
              button: LiveButton.left,
              clicks: clicks,
            );
        expect(script.sent.where((events) => events.isNotEmpty).toList(), [
          [pointer(LivePointerAct.down, 1)],
          [pointer(LivePointerAct.up, 1)],
          [pointer(LivePointerAct.down, 2)],
          [pointer(LivePointerAct.up, 2)],
          [
            const PointerLiveInput(
              act: LivePointerAct.move,
              x: 0,
              y: 0,
              button: LiveButton.left,
              clicks: 0,
            ),
          ],
          [const WheelLiveInput(x: 640, y: 400, dx: 0, dy: 48)],
        ]);

        // A press gave the page the keys: a named key and Ctrl+A go as keys,
        // a character as text.
        script.sent.clear();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        tester.testTextInput.updateEditingValue(
          const TextEditingValue(text: "${keysSentinel}hé"),
        );
        await tester.pump();
        KeyLiveInput control(LiveKeyAct act) =>
            keyed(act, "Control", "ControlLeft", ctrl: act == LiveKeyAct.down);
        expect(script.sent, [
          [keyed(LiveKeyAct.down, "Enter", "Enter")],
          [keyed(LiveKeyAct.up, "Enter", "Enter")],
          [control(LiveKeyAct.down)],
          [keyed(LiveKeyAct.down, "a", "KeyA", ctrl: true)],
          [keyed(LiveKeyAct.up, "a", "KeyA", ctrl: true)],
          [control(LiveKeyAct.up)],
          [const TextLiveInput(text: "hé")],
        ]);

        // Ctrl+Alt+Esc brings the focus to the head, letting go of the keys.
        script.sent.clear();
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        final giveBack = tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, "Give back control"),
        );
        expect(giveBack.focusNode!.hasPrimaryFocus, isTrue);
        expect(
          script.sent.expand((events) => events).map((e) {
            final key = e as KeyLiveInput;
            return (key.act, key.key);
          }),
          [
            (LiveKeyAct.down, "Control"),
            (LiveKeyAct.down, "Alt"),
            (LiveKeyAct.up, "Control"),
            (LiveKeyAct.up, "Alt"),
          ],
        );
        await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);

        await tester.tap(find.text("Give back control"));
        await tell(tester, script, StateLiveViewEvent(view: tabState()));
        expect(script.calls, contains("give back"));
        expect(doing(tester), "Watching");
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );

    testWidgets("in control, by touch: a tap clicks, a double tap clicks "
        "twice, one finger scrolls, two zoom", (tester) async {
      final script = await pumpView(tester, control: true);
      await tell(tester, script, frame(tabState()));
      expect(script.calls, ["take"]);
      await tell(
        tester,
        script,
        StateLiveViewEvent(view: tabState(control: LiveControl.mine)),
      );
      expect(find.text("Keyboard"), findsOne);
      final box = frameBox(tester);
      final middle = box.center;
      script.sent.clear();

      await tester.tapAt(middle);
      await tester.tapAt(middle);
      await tester.pump();
      expect(script.sent.where((events) => events.isNotEmpty).toList(), [
        tap((x: 640, y: 400)),
        tap((x: 640, y: 400)),
      ]);
      expect(frameBox(tester), box);

      // The finger moves up 20 pixels of a frame drawn at half size, so
      // the page scrolls down 40.
      script.sent.clear();
      final finger = await tester.startGesture(middle);
      await finger.moveBy(const Offset(0, -10));
      await finger.moveBy(const Offset(0, -10));
      await finger.up();
      expect(script.sent.where((events) => events.isNotEmpty).toList(), [
        [const WheelLiveInput(x: 640, y: 400, dx: 0, dy: 20)],
        [const WheelLiveInput(x: 640, y: 400, dx: 0, dy: 20)],
      ]);

      script.sent.clear();
      final one = await tester.startGesture(middle - const Offset(20, 0));
      final two = await tester.startGesture(middle + const Offset(20, 0));
      await one.moveBy(const Offset(-100, 0));
      await two.moveBy(const Offset(100, 0));
      await one.up();
      await two.up();
      await tester.pump();
      expect(script.sent, everyElement(isEmpty));
      expect(frameBox(tester).width, greaterThan(box.width));
    });

    testWidgets(
      "watching, by touch: one finger moves the view, sends nothing",
      (tester) async {
        final script = await pumpView(tester);
        await tell(tester, script, frame(tabState()));
        final middle = frameBox(tester).center;
        await tester.drag(find.byType(RawImage), const Offset(100, 0));
        await tester.tapAt(middle);
        expect(script.sent, everyElement(isEmpty));
      },
    );

    testWidgets("watching, a double tap zooms the frame to the stage's "
        "height, and another fits it again", (tester) async {
      final script = await pumpView(tester);
      await tell(tester, script, frame(tabState()));
      final stage = tester.getRect(find.byType(LiveStage));
      final fitted = frameBox(tester);
      expect(fitted.width, stage.width);
      expect(fitted.height, lessThan(stage.height));
      Future<void> doubleTap() async {
        await tester.tapAt(fitted.center);
        await tester.tapAt(fitted.center);
        await tester.pump();
      }

      await doubleTap();
      expect(frameBox(tester).height, moreOrLessEquals(stage.height));
      expect(frameBox(tester).width, greaterThan(stage.width));
      await doubleTap();
      expect(frameBox(tester), fitted);
      expect(script.sent, everyElement(isEmpty));
    });

    testWidgets("says a refusal, and the agent's wait", (tester) async {
      final script = await pumpView(tester);
      await tell(tester, script, frame(tabState(control: LiveControl.other)));
      expect(doing(tester), "Another device has control");
      script.answerTake = () async => throw const FailedCallException(
        error: ErrorView(
          kind: ErrorKind.other,
          message: "This computer refused.",
        ),
      );
      await tester.tap(find.text("Take control"));
      await tester.pump();
      expect(find.text("This computer refused."), findsOne);

      await tell(
        tester,
        script,
        StateLiveViewEvent(view: tabState(waiting: true)),
      );
      expect(
        find.text("Your agent is waiting for you to give back the browser."),
        findsOne,
      );
    });

    testWidgets("pauses until Go on, and says why it closed", (tester) async {
      final script = await pumpView(tester);
      await tell(tester, script, frame(tabState()));
      await tell(tester, script, const PausedLiveViewEvent());
      expect(doing(tester), "Paused");
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, "Take control"),
            )
            .enabled,
        isFalse,
      );
      expect(Focus.of(tester.element(find.text("Resume"))).hasFocus, isTrue);
      await tester.tap(find.text("Resume"));
      await tester.pump();
      expect(script.calls, contains("go on"));
      expect(find.text("Resume"), findsNothing);

      await tell(
        tester,
        script,
        const ClosedLiveViewEvent(why: "This computer didn't answer."),
      );
      expect(find.text("This computer didn't answer."), findsOne);
      expect(doing(tester), "Closed");
    });

    testWidgets("says only why it closed, and holds nothing of the page or "
        "of what was typed", (tester) async {
      final script = await pumpView(tester);
      await tell(
        tester,
        script,
        frame(tabState(control: LiveControl.mine, waiting: true)),
      );
      await tester.pump();
      final drawn = tester.widget<RawImage>(find.byType(RawImage)).image!;
      if (find.text("Keyboard").evaluate().isNotEmpty) {
        await tester.tap(find.text("Keyboard"));
        await tester.pump();
      }
      // A word half typed, and the mouse down on the page, as it closes.
      final typing = tester.widget<TextField>(find.byType(TextField));
      const half = "${keysSentinel}hunt";
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: half,
          selection: TextSelection.collapsed(offset: half.length),
          composing: TextRange(start: keysSentinel.length, end: half.length),
        ),
      );
      await tester.pump();
      expect(typing.controller!.text, half);
      final mouse = await tester.startGesture(
        frameBox(tester).center,
        kind: PointerDeviceKind.mouse,
      );

      await tell(tester, script, const PausedLiveViewEvent());
      await tell(
        tester,
        script,
        const ClosedLiveViewEvent(why: "This computer didn't answer."),
      );
      await mouse.moveBy(const Offset(10, 10));
      await mouse.up();
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(doing(tester), "Closed");
      expect(find.text("Your agent's browser"), findsOne);
      for (final gone in [
        "Sign in · Shop",
        "shop.example",
        "Keyboard",
        "Give back control",
        "Resume",
        "Your agent is waiting for you to give back the browser.",
      ]) {
        expect(find.text(gone), findsNothing);
      }
      expect(find.byType(RawImage), findsNothing);
      // Only the test's own handle is left.
      expect(drawn.debugGetOpenHandleStackTraces(), hasLength(1));
      expect(typing.controller!.text, keysSentinel);
    }, variant: TargetPlatformVariant.all());

    for (final (how, gone) in <(String, Update)>[
      ("its chat's deletion", const ChatsUpdate(chats: [])),
      (
        "a sign-out",
        const SessionUpdate(
          session: SignedOutSessionView(signUpUnfinished: false),
        ),
      ),
    ]) {
      testWidgets("is gone at once after $how", (tester) async {
        final t = TestStore()..signIn();
        final kept = chatSummary("a", "Look at my notes");
        t.apply(ChatsUpdate(chats: [kept, chatSummary("b", "Another")]));
        final script = await pumpView(tester, t: t);
        await tell(tester, script, frame(tabState()));
        t.apply(ChatsUpdate(chats: [kept]));
        await tester.pump();
        expect(find.byType(RawImage), findsOne);

        t.apply(gone);
        await tester.pump();
        expect(find.byType(LiveViewPage), findsNothing);
        expect(find.text("Open"), findsOne);
        expect(script.calls.last, "close");
        // A page removed twice would throw.
        t.apply(const ChatsUpdate(chats: []));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets("is hidden while the app is, and closes the view as it "
        "closes", (tester) async {
      final script = await pumpView(tester);
      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      expect(script.calls, ["hidden true", "hidden false"]);
      await tester.tap(find.byTooltip("Close"));
      await tester.pumpAndSettle();
      expect(find.byType(LiveViewPage), findsNothing);
      expect(script.calls.last, "close");
    });
  });

  group("the hand-over's card", () {
    Future<List<bool>> pumpCard(
      WidgetTester tester, {
      QuestionState state = const WaitingQuestionState(),
      List<String>? sent,
      List<bool>? opened,
    }) async {
      final t = TestStore()..signIn();
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: HandOverCard(
              handOver: HandOverBlockContent(
                call: "n-call",
                task: "Sign in to shop.example",
                answers: const ["Done", "I couldn't"],
                state: state,
              ),
              actions: actions(t, sent: sent, opened: opened),
            ),
          ),
        ),
      );
      return [
        for (final answer in ["Done", "I couldn't"])
          tester
              .widget<OutlinedButton>(
                find.widgetWithText(OutlinedButton, answer),
              )
              .enabled,
      ];
    }

    testWidgets("shows the task, opens the browser, and sends an answer "
        "once", (tester) async {
      final sent = <String>[];
      final opened = <bool>[];
      expect(await pumpCard(tester, sent: sent, opened: opened), [true, true]);
      expect(find.text("Sign in to shop.example"), findsOne);
      await tester.tap(find.text("Open the browser"));
      expect(opened, [true]);
      await tester.tap(find.text("Done"));
      await tester.pump();
      await tester.tap(find.text("Done"));
      expect(sent, ["Done"]);
    });

    testWidgets("reads as answered once a message follows", (tester) async {
      final live = await pumpCard(
        tester,
        state: const AnsweredQuestionState(picked: 1),
      );
      expect(live, [false, false]);
      expect(find.text("Open the browser"), findsNothing);
      expect(
        tester.getSemantics(find.text("I couldn't")),
        isSemantics(isSelected: true),
      );
    });
  });

  testWidgets("a browser call's card offers to watch it while it works", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    final opened = <bool>[];
    Future<void> pumpCall(
      String name,
      ToolStatus status, {
      bool watch = true,
    }) => tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ToolCallCard(
            call: ToolCallBlockContent(
              node: "n",
              name: name,
              title: ToolTitle(action: name),
              input: "{}",
              status: status,
              output: const [],
              effects: const [],
              watch: watch,
            ),
            actions: actions(t, opened: opened),
          ),
        ),
      ),
    );
    for (final status in [ToolStatus.writing, ToolStatus.running]) {
      await pumpCall("browser_open", status);
      await tester.tap(find.text("Watch"));
    }
    expect(opened, [false, false]);
    // Otherwise the header's "Browser" opens the same view.
    for (final status in [
      ToolStatus.waiting,
      ToolStatus.denied,
      ToolStatus.done,
      ToolStatus.failed,
    ]) {
      await pumpCall("browser_open", status);
      expect(find.text("Watch"), findsNothing);
    }
    await pumpCall("read_file", ToolStatus.running, watch: false);
    expect(find.text("Watch"), findsNothing);
  });

  testWidgets("a chat's header offers its browser once it has one", (
    tester,
  ) async {
    final opened = <String>[];
    final t = TestStore(
      liveView: (chat, maxWidth) {
        opened.add(chat);
        return ScriptedView();
      },
    )..signIn();
    Future<void> pumpHeader({required bool browser}) => tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ChatHeader(
            store: t.store,
            chat: ChatView(
              id: "a",
              home: "cloud",
              title: "A mug from the shop",
              run: RunView.idle,
              modelQuiet: false,
              pending: false,
              held: true,
              browser: browser,
            ),
          ),
        ),
      ),
    );
    await pumpHeader(browser: false);
    expect(find.text("Browser"), findsNothing);
    await pumpHeader(browser: true);
    expect(find.bySemanticsLabel("See the agent's browser"), findsOneWidget);
    await tester.tap(find.text("Browser"));
    // The wait's spinner never settles: pump past the route's transition.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(LiveViewPage), findsOneWidget);
    expect(opened, ["a"]);
  });
}

/// A chat's actions on `t`'s store, whose sends go into `sent` and opened
/// views, by whether they take control, into `opened`.
BlockActions actions(TestStore t, {List<String>? sent, List<bool>? opened}) =>
    BlockActions(
      dispatch: t.store.dispatch,
      send: (text) => sent?.add(text),
      goOn: () {},
      picture: t.store.picture,
      attached: t.store.attached,
      report: t.store.reportReply,
      blocks: t.store.blocks,
      models: t.store.models,
      homes: t.store.homes,
      settings: t.store.settings,
      modelName: t.store.modelName,
      chat: "a",
      run: RunView.idle,
      onEdit: (_) {},
      onCredits: () {},
      onMemory: () {},
      onAbout: () {},
      onFile: (_, {folder = false}) {},
      onBrowser: ({required control}) => opened?.add(control),
    );
