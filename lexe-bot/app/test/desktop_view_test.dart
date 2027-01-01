// The view of a cloud home's desktop over a scripted view: its words on the
// way to the screen, control and its lapse, the keys by their codes and
// those that leave the screen, a sleep, a desktop that can't wake and
// Cloud without its computer, hiding; and "Desktop" in a cloud chat's header.

import 'dart:async' show Completer, unawaited;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppDesktopViewInterface, DesktopViewNext;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatView,
        ClosedDesktopScreenEvent,
        ControlLapsedDesktopScreenEvent,
        CreditsUpdate,
        CreditsView,
        DesktopClosed,
        DesktopScreenEvent,
        DesktopStep,
        FrameDesktopScreenEvent,
        HomesUpdate,
        KeyLiveInput,
        LiveInput,
        LiveKeyAct,
        MethodsView,
        RunView,
        StepDesktopScreenEvent,
        TextLiveInput,
        WakeStep,
        WakingHomeState,
        WhyOut;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show KeyDownEvent, LogicalKeyboardKey, PhysicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/live_view.dart' show codeKeyDown, keysSentinel;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/route/desktop_view.dart' show DesktopViewPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show ErrorLine;
import 'package:lexe_bot/widget/live_stage.dart' show LiveStage;

import 'credit_views.dart' show standingSummary;
import 'fixtures.dart';

/// A view of the desktop whose events the test tells, and what it was asked.
class ScriptedDesktop implements AppDesktopViewInterface {
  final List<DesktopScreenEvent> told = [];
  final List<Completer<DesktopViewNext>> waiting = [];
  final List<List<LiveInput>> sent = [];
  final List<String> calls = [];

  void tell(DesktopScreenEvent event) {
    if (this.waiting.isNotEmpty) {
      this.waiting.removeAt(0).complete(DesktopViewNext(event: event));
    } else {
      this.told.add(event);
    }
  }

  @override
  Future<DesktopViewNext> next() async {
    if (this.told.isNotEmpty) {
      return DesktopViewNext(event: this.told.removeAt(0));
    }
    final next = Completer<DesktopViewNext>();
    this.waiting.add(next);
    return next.future;
  }

  @override
  void input({required List<LiveInput> events}) => this.sent.add(events);

  @override
  void setControl({required bool take}) => this.calls.add("control $take");

  @override
  void setHidden({required bool hidden}) => this.calls.add("hidden $hidden");

  @override
  void close() => this.calls.add("close");
}

final frame = FrameDesktopScreenEvent(
  width: 1280,
  height: 800,
  pixels: Uint8List(1280 * 800 * 4),
);

StepDesktopScreenEvent step(DesktopStep step) =>
    StepDesktopScreenEvent(step: step);

/// The page over the views that `opened` gathers, each scripted, at `size`,
/// whose frames decode to a test image.
Future<List<ScriptedDesktop>> pumpDesktop(
  WidgetTester tester, {
  TestStore? store,
  Size size = const Size(640, 800),
}) async {
  final image = (await tester.runAsync(
    () => createTestImage(width: 4, height: 2),
  ))!;
  addTearDown(image.dispose);
  final opened = <ScriptedDesktop>[];
  final t = store ?? (TestStore()..signIn());
  tester.view.physicalSize = size;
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
                  builder: (_) => DesktopViewPage(
                    open: (home) {
                      expect(home, "cloud");
                      return opened.last;
                    },
                    store: t.store,
                    home: "cloud",
                    decode: (_, _, _) async => image.clone(),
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
  opened.add(ScriptedDesktop());
  await tester.tap(find.text("Open"));
  // The wait's spinner never settles: pump past the route's transition.
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  return opened;
}

/// Tells `event`, then shows what follows.
Future<void> tell(
  WidgetTester tester,
  ScriptedDesktop view,
  DesktopScreenEvent event,
) async {
  view.tell(event);
  await tester.pump();
  await tester.pump();
}

KeyLiveInput keyed(
  LiveKeyAct act,
  String key,
  String code, {
  bool shift = false,
}) => KeyLiveInput(
  act: act,
  key: key,
  code: code,
  ctrl: false,
  shift: shift,
  alt: false,
  meta: false,
);

void main() {
  test("a key goes by its code, a character's too, and one with no code "
      "as text", () {
    KeyLiveInput? down(
      PhysicalKeyboardKey physical,
      LogicalKeyboardKey logical, [
      String? character,
    ]) => codeKeyDown(
      KeyDownEvent(
        physicalKey: physical,
        logicalKey: logical,
        character: character,
        timeStamp: Duration.zero,
      ),
      ctrl: false,
      shift: false,
      alt: false,
      meta: false,
    );
    expect(
      down(PhysicalKeyboardKey.keyA, LogicalKeyboardKey.keyA, "a"),
      keyed(LiveKeyAct.down, "a", "KeyA"),
    );
    expect(
      down(PhysicalKeyboardKey.space, LogicalKeyboardKey.space, " "),
      keyed(LiveKeyAct.down, " ", "Space"),
    );
    expect(
      down(PhysicalKeyboardKey.numpad1, LogicalKeyboardKey.numpad1, "1"),
      isNull,
    );
  });

  testWidgets("says each step on the way to the screen, then draws it", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.apply(
      HomesUpdate(
        homes: cloudIn(const WakingHomeState(step: WakeStep.placing)),
      ),
    );
    final [view] = await pumpDesktop(tester, store: t);
    expect(find.text("Desktop"), findsOne);
    expect(find.text("Cloud"), findsOne);
    expect(find.text("View only"), findsOne);

    await tell(tester, view, step(DesktopStep.waking));
    expect(find.text("Waking Cloud…"), findsOne);
    expect(find.textContaining("usually takes under a minute"), findsOne);
    expect(find.text("Take control"), findsNothing);
    for (final (next, words) in [
      (DesktopStep.checking, "Checking Cloud's server…"),
      (DesktopStep.connecting, "Connecting to the desktop…"),
      // Open, the screen waits for its server's first paint.
      (DesktopStep.open, "Connecting to the desktop…"),
    ]) {
      await tell(tester, view, step(next));
      expect(find.text(words), findsOne);
    }
    expect(find.text("Take control"), findsOne);

    await tell(tester, view, frame);
    expect(find.byType(RawImage), findsOne);
    expect(find.text("Connecting to the desktop…"), findsNothing);
    // The frame fills the box's width, its shape kept.
    expect(tester.getSize(find.byType(RawImage)), const Size(640, 400));
    // Watching, input only says the person is there.
    await tester.tapAt(tester.getCenter(find.byType(RawImage)));
    expect(view.sent, everyElement(isEmpty));

    // A dropped stream draws its own screen once open again.
    await tell(tester, view, step(DesktopStep.reconnecting));
    expect(find.byType(RawImage), findsNothing);
    expect(find.text("Reconnecting to the desktop…"), findsOne);
  });

  testWidgets(
    "takes control with the modifiers held, sends keys by their codes, "
    "gives the focus back on Ctrl+Alt+Esc, and says a lapse",
    (tester) async {
      final [view] = await pumpDesktop(tester);
      await tell(tester, view, step(DesktopStep.open));
      await tell(tester, view, frame);

      // Shift was down before the take, so the desktop hears it with it.
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.tap(find.text("Take control"));
      await tester.pump();
      await tester.pump();
      expect(view.calls, contains("control true"));
      expect(find.text("You have control"), findsOne);
      expect(find.text("Stop controlling"), findsOne);
      expect(
        find.text("Your agent's browser waits while you have control."),
        findsOne,
      );
      expect(
        find.text(
          "What you type goes to the desktop, including Escape. Press "
          "Ctrl+Alt+Esc to come back here.",
        ),
        findsOne,
      );
      expect(view.sent.where((events) => events.isNotEmpty).first, [
        keyed(LiveKeyAct.down, "Shift", "ShiftLeft", shift: true),
      ]);

      // A letter goes as its key, by its code, and Escape too.
      view.sent.clear();
      // With Shift held, the key types "A", as a Mac's does.
      await tester.sendKeyDownEvent(LogicalKeyboardKey.keyA, character: "A");
      await tester.sendKeyUpEvent(LogicalKeyboardKey.keyA);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      expect(view.sent, [
        [keyed(LiveKeyAct.down, "A", "KeyA", shift: true)],
        [keyed(LiveKeyAct.up, "A", "KeyA", shift: true)],
        [keyed(LiveKeyAct.up, "Shift", "ShiftLeft")],
        [keyed(LiveKeyAct.down, "Escape", "Escape")],
        [keyed(LiveKeyAct.up, "Escape", "Escape")],
      ]);

      // Ctrl+Alt+Esc brings the focus to the head, letting go of the keys.
      view.sent.clear();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      final stop = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, "Stop controlling"),
      );
      expect(stop.focusNode!.hasPrimaryFocus, isTrue);
      expect(
        view.sent.expand((events) => events).map((e) {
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

      await tell(tester, view, const ControlLapsedDesktopScreenEvent());
      expect(find.text("View only"), findsOne);
      expect(
        find.text("Control ended after 2 minutes without input."),
        findsOne,
      );
      expect(find.text("Take control"), findsOne);

      // The focus stays on the button as it changes.
      await tester.tap(find.text("Take control"));
      await tester.pump();
      stop.focusNode!.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(find.text("Take control"), findsOne);
      expect(stop.focusNode!.hasPrimaryFocus, isTrue);

      await tester.tap(find.text("Take control"));
      await tester.pump();
      await tester.tap(find.text("Stop controlling"));
      await tester.pump();
      expect(view.calls.where((call) => call.startsWith("control")), [
        "control true",
        "control true",
        "control false",
        "control true",
        "control false",
      ]);
      expect(
        find.text("Control ended after 2 minutes without input."),
        findsNothing,
      );
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  // A desktop's sizes, a phone's (portrait, landscape and narrow), and a
  // tablet's.
  for (final (platform, size) in [
    (TargetPlatform.macOS, const Size(1280, 820)),
    (TargetPlatform.macOS, const Size(900, 700)),
    (TargetPlatform.iOS, const Size(390, 844)),
    (TargetPlatform.iOS, const Size(844, 390)),
    (TargetPlatform.android, const Size(320, 640)),
    (TargetPlatform.iOS, const Size(1194, 834)),
  ]) {
    testWidgets(
      "control moves nothing at ${size.width} by ${size.height}",
      (tester) async {
        final waits = find.text(
          "Your agent's browser waits while you have control.",
        );
        final typed = find.textContaining("What you type goes to the desktop");
        final lapsed = find.text(
          "Control ended after 2 minutes without input.",
        );
        final keyboard = find.text("Keyboard");
        final take = find.widgetWithText(OutlinedButton, "Take control");
        final stop = find.widgetWithText(FilledButton, "Stop controlling");
        final phone = platform != TargetPlatform.macOS;
        final [view] = await pumpDesktop(tester, size: size);
        await tell(tester, view, step(DesktopStep.open));
        await tell(tester, view, frame);
        final stage = tester.getRect(find.byType(LiveStage));
        final button = tester.getRect(take);

        void watching({required bool lapse}) {
          expect(take, findsOne);
          expect(stop, findsNothing);
          expect(waits, findsNothing);
          expect(typed, findsNothing);
          expect(lapsed, lapse ? findsOne : findsNothing);
          expect(keyboard, findsNothing);
          expect(tester.getRect(find.byType(LiveStage)), stage);
          expect(tester.getRect(take), button);
        }

        Future<void> takeControl() async {
          await tester.tap(take);
          await tester.pump();
          expect(take, findsNothing);
          expect(stop, findsOne);
          expect(waits, findsOne);
          expect(typed, findsOne);
          expect(lapsed, findsNothing);
          expect(keyboard, phone ? findsOne : findsNothing);
          expect(tester.getRect(find.byType(LiveStage)), stage);
          expect(tester.getRect(stop), button);
        }

        watching(lapse: false);
        await takeControl();
        await tester.tap(stop);
        await tester.pump();
        watching(lapse: false);
        await takeControl();
        await tell(tester, view, const ControlLapsedDesktopScreenEvent());
        watching(lapse: true);
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }

  testWidgets("a phone's keyboard types text", (tester) async {
    final [view] = await pumpDesktop(tester);
    await tell(tester, view, step(DesktopStep.open));
    await tell(tester, view, frame);
    await tester.tap(find.text("Take control"));
    await tester.pump();
    expect(
      find.text("What you type goes to the desktop, including Escape."),
      findsOne,
    );
    await tester.tap(find.text("Keyboard"));
    await tester.pump();
    view.sent.clear();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: "${keysSentinel}hé"),
    );
    await tester.pump();
    expect(view.sent, [
      [const TextLiveInput(text: "hé")],
    ]);
  });

  testWidgets("wakes a desktop that slept from its close", (tester) async {
    final opened = await pumpDesktop(tester);
    await tell(tester, opened.first, step(DesktopStep.open));
    await tell(tester, opened.first, frame);
    await tell(
      tester,
      opened.first,
      const ClosedDesktopScreenEvent(
        cause: DesktopClosed.slept,
        why: "The desktop went to sleep.",
      ),
    );
    expect(find.text("Closed"), findsOne);
    expect(find.text("The desktop went to sleep."), findsOne);
    expect(find.text("Take control"), findsNothing);
    expect(Focus.of(tester.element(find.text("Wake Cloud"))).hasFocus, isTrue);

    opened.add(ScriptedDesktop());
    await tester.tap(find.text("Wake Cloud"));
    await tester.pump();
    expect(opened.first.calls.last, "close");
    await tell(tester, opened.last, step(DesktopStep.waking));
    expect(find.text("Waking Cloud…"), findsOne);
    expect(find.text("The desktop went to sleep."), findsNothing);
  });

  testWidgets("a desktop that can't wake for want of credit offers the "
      "credit", (tester) async {
    final t = TestStore()..signIn();
    final credits = t.store.readCredit!;
    t.apply(
      CreditsUpdate(
        credits: CreditsView(
          balanceMicro: 0,
          balance: "0 credits",
          spendable: "0 credits",
          worth: r"1,000 credits are worth $1.",
          outOfCredit: true,
          whyOut: WhyOut.usedUp,
          summary: standingSummary(WhyOut.usedUp),
          plan: credits.plan,
          can: credits.can,
          offer: credits.offer,
          methods: const MethodsView(wallets: []),
        ),
      ),
    );
    final [view] = await pumpDesktop(tester, store: t);
    await tell(
      tester,
      view,
      const ClosedDesktopScreenEvent(
        cause: DesktopClosed.cannotWake,
        why: "Cloud can't wake.",
      ),
    );
    expect(find.text("Cloud can't wake."), findsOne);
    expect(find.text("See your credit"), findsOne);
    expect(find.text("Wake Cloud"), findsNothing);
  });

  testWidgets("a desktop of Cloud without its computer offers the plan", (
    tester,
  ) async {
    final [view] = await pumpDesktop(tester);
    await tell(
      tester,
      view,
      const ClosedDesktopScreenEvent(
        cause: DesktopClosed.withoutComputer,
        why: "Cloud has no computer.",
      ),
    );
    expect(find.text("Cloud has no computer."), findsOne);
    expect(find.byType(ErrorLine), findsNothing);
    expect(find.text("See the plan"), findsOne);
    expect(find.text("See your credit"), findsNothing);
    expect(find.text("Wake Cloud"), findsNothing);
  });

  testWidgets("a desktop of Cloud that awaits its computer offers nothing", (
    tester,
  ) async {
    final [view] = await pumpDesktop(tester);
    await tell(
      tester,
      view,
      const ClosedDesktopScreenEvent(
        cause: DesktopClosed.computerAtNextWake,
        why: "The desktop comes when Cloud next wakes.",
      ),
    );
    expect(find.text("The desktop comes when Cloud next wakes."), findsOne);
    expect(find.byType(ErrorLine), findsNothing);
    for (final offer in ["See the plan", "See your credit", "Wake Cloud"]) {
      expect(find.text(offer), findsNothing);
    }
  });

  testWidgets("is hidden while the app is or a page covers it, and closes "
      "the view as it closes", (tester) async {
    final [view] = await pumpDesktop(tester);
    view.calls.clear();
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    expect(view.calls, ["hidden true", "hidden false"]);

    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    unawaited(
      navigator.push(
        MaterialPageRoute<void>(builder: (_) => const Text("Over")),
      ),
    );
    await tester.pumpAndSettle();
    navigator.pop();
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(view.calls, [
      "hidden true",
      "hidden false",
      "hidden true",
      "hidden false",
    ]);

    await tester.tap(find.byTooltip("Close"));
    await tester.pumpAndSettle();
    expect(find.byType(DesktopViewPage), findsNothing);
    expect(view.calls, contains("close"));
  });

  testWidgets("a cloud chat's header offers its desktop", (tester) async {
    final opened = <String>[];
    final t = TestStore(
      desktopView: (home) {
        opened.add(home);
        return ScriptedDesktop();
      },
    )..signIn();
    Future<void> pumpHeader(String home) => tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ChatHeader(
            store: t.store,
            chat: ChatView(
              id: "a",
              home: home,
              title: "A mug from the shop",
              run: RunView.idle,
              modelQuiet: false,
              pending: false,
              held: true,
              browser: false,
            ),
          ),
        ),
      ),
    );
    await pumpHeader("laptop");
    expect(find.text("Desktop"), findsNothing);
    await pumpHeader("cloud");
    await tester.tap(find.text("Desktop"));
    // The wait's spinner never settles: pump past the route's transition.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(DesktopViewPage), findsOneWidget);
    expect(opened, ["cloud"]);
  });
}
