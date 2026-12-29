// Settings' choice of whether the agent asks before it sends mail or invites
// people, over the fake: in `send_auto` it goes ahead, in `mail_connected` it
// asks. Going ahead asks for a confirmation first, as for an act that can't be
// undone, and asking doesn't. Each other control of the section keeps it as
// shown.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ApprovalMode, Intent, Pays, SendMode, SendView, SetSettingsIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;

import 'fake.dart';

/// Settings over the fake in `scenario`, tall enough to build all of it,
/// once its settings and models are read. Each intent sent is recorded in
/// `sent`, and with `writes` off the fake never gets a `set_settings`, so
/// the view stays as it was.
Future<({ClientStore store, List<Intent> sent})> pumpOn(
  WidgetTester tester,
  String scenario, {
  bool writes = true,
}) async {
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  final store = await tester.runAsync(() async {
    final client = AppClient.fake(scenario: scenario, pays: Pays.here);
    final store = ClientStore(
      dispatch: (intent) {
        sent.add(intent);
        if (writes || intent is! SetSettingsIntent) {
          client.dispatch(intent: intent);
        }
      },
      nextUpdates: client.nextUpdates,
      onClose: () {
        client.close();
        client.dispose();
      },
    );
    addTearDown(store.close);
    await until(
      () =>
          store.models.value.isNotEmpty &&
          store.settings.value?.send.mode ==
              (scenario == "send_auto" ? SendMode.auto : SendMode.ask),
    );
    return store;
  });
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: store!, onChat: (_) {}),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (store: store, sent: sent);
}

SendView sendOf(ClientStore store) => store.settings.value!.send;

const String askFirst = "Ask me first";
const String goAhead = "Go ahead without asking";

/// The choice's rows.
final Finder choice = find.byType(RadioGroup<SendMode>);

/// The choice's row that says `words`, as the approval mode's do too.
Finder row(String words) => find.descendant(
  of: choice,
  matching: find.widgetWithText(RawRadio<SendMode>, words),
);

/// The row chosen, as drawn.
SendMode? shown(WidgetTester tester) =>
    tester.widget<RadioGroup<SendMode>>(choice).groupValue;

/// The `set_settings` intents sent.
List<SetSettingsIntent> sets(List<Intent> sent) =>
    sent.whereType<SetSettingsIntent>().toList();

void main() {
  for (final (scenario, mode) in [
    ("mail_connected", SendMode.ask),
    ("send_auto", SendMode.auto),
  ]) {
    testWidgets("$scenario: the view's label stands over the approval mode's "
        "two choices and the view's detail, with ${mode.name} chosen, as a "
        "screen reader says too", (tester) async {
      final semantics = tester.ensureSemantics();
      final (:store, sent: _) = await pumpOn(tester, scenario);
      final send = sendOf(store);
      expect(send.mode, mode);
      expect(shown(tester), mode);
      expect(
        find.descendant(of: choice, matching: find.byType(RawRadio<SendMode>)),
        findsNWidgets(2),
      );

      // Under the mode's choices, in the same words, and before "Remember
      // across chats".
      final modeChoice = find.byType(RadioGroup<ApprovalMode>);
      final parts = [
        find.text("Before the agent changes things"),
        find.descendant(of: modeChoice, matching: find.text(askFirst)),
        find.descendant(of: modeChoice, matching: find.text(goAhead)),
        find.text(send.label),
        row(askFirst),
        row(goAhead),
        find.text(send.detail),
        find.text("Remember across chats"),
      ];
      final tops = [for (final part in parts) tester.getTopLeft(part).dy];
      expect(tops, [...tops]..sort());
      expect(tops.toSet(), hasLength(parts.length));

      expect(
        tester.getSemantics(find.text(send.label)),
        isSemantics(label: send.label, isHeader: true),
      );
      for (final (words, value) in [
        (askFirst, SendMode.ask),
        (goAhead, SendMode.auto),
      ]) {
        expect(
          tester.getSemantics(row(words)),
          isSemantics(
            label: words,
            isInMutuallyExclusiveGroup: true,
            isChecked: value == mode,
            isEnabled: true,
          ),
        );
      }
      semantics.dispose();
    });
  }

  testWidgets("stands under the heading that the offer to connect mail names", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (:store, sent: _) = await pumpOn(tester, "send_auto");
    final send = sendOf(store);
    final name = RegExp(
      r'under "(.+)" in Settings\.$',
    ).firstMatch(send.mail)!.group(1)!;
    final heading = find.text(name);
    expect(
      tester.getSemantics(heading),
      isSemantics(label: name, isHeader: true),
    );
    expect(
      tester.getTopLeft(heading).dy,
      lessThan(tester.getTopLeft(find.text(send.label)).dy),
    );
    semantics.dispose();
  });

  testWidgets("going ahead asks first in the view's words, the act in the "
      "error color and Cancel focused; confirming sends send: auto with the "
      "rest as shown, and the choice follows the view", (tester) async {
    final (:store, :sent) = await pumpOn(tester, "mail_connected");
    final before = store.settings.value!;
    await tester.tap(row(goAhead));
    await tester.pumpAndSettle();

    final dialog = find.byType(AlertDialog);
    final confirm = before.send.confirm;
    for (final text in [confirm.title, confirm.body, confirm.action]) {
      expect(find.descendant(of: dialog, matching: find.text(text)), findsOne);
    }
    final act = tester.widget<FilledButton>(
      find.widgetWithText(FilledButton, confirm.action),
    );
    final p = LxPalette.of(tester.element(dialog));
    expect(act.style!.backgroundColor!.resolve({}), p.error);
    expect(Focus.of(tester.element(find.text("Cancel"))).hasPrimaryFocus, true);
    expect(sets(sent), isEmpty);

    await tester.tap(find.text(confirm.action));
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
    expect(sets(sent), [
      SetSettingsIntent(
        model: before.model,
        modelFixed: before.modelFixed,
        mode: before.mode,
        send: SendMode.auto,
        memory: before.memory,
      ),
    ]);
    await waitForSettings(
      tester,
      store,
      (settings) => settings.send.mode == SendMode.auto,
    );
    expect(shown(tester), SendMode.auto);
    expect(find.text(sendOf(store).detail), findsOne);
  });

  for (final (way, leave) in <(String, Future<void> Function(WidgetTester))>[
    ("Cancel", (tester) => tester.tap(find.text("Cancel"))),
    ("Enter", (tester) => tester.sendKeyEvent(LogicalKeyboardKey.enter)),
    ("Escape", (tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape)),
    ("a tap outside", (tester) => tester.tapAt(const Offset(8, 8))),
    ("the back button", (tester) => tester.binding.handlePopRoute()),
  ]) {
    testWidgets("leaving the question by $way sends nothing and leaves "
        "\"$askFirst\" chosen", (tester) async {
      final (store: _, :sent) = await pumpOn(tester, "mail_connected");
      await tester.tap(row(goAhead));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsOne);

      await leave(tester);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.byType(SettingsPage), findsOne);
      expect(sets(sent), isEmpty);
      expect(shown(tester), SendMode.ask);
    });
  }

  testWidgets("asking sends send: ask at once, with the rest as shown and no "
      "question", (tester) async {
    final (:store, :sent) = await pumpOn(tester, "send_auto");
    final before = store.settings.value!;
    await tester.tap(row(askFirst));
    await tester.pump();
    expect(find.byType(AlertDialog), findsNothing);
    expect(sets(sent), [
      SetSettingsIntent(
        model: before.model,
        modelFixed: before.modelFixed,
        mode: before.mode,
        send: SendMode.ask,
        memory: before.memory,
      ),
    ]);
    await waitForSettings(
      tester,
      store,
      (settings) => settings.send.mode == SendMode.ask,
    );
    expect(shown(tester), SendMode.ask);
  });

  for (final (scenario, mode, other) in [
    ("mail_connected", SendMode.ask, goAhead),
    ("send_auto", SendMode.auto, askFirst),
  ]) {
    testWidgets("$scenario: the choice shows the view, not the tap: while the "
        "view stays, so does the choice", (tester) async {
      final (:store, :sent) = await pumpOn(tester, scenario, writes: false);
      await tester.tap(row(other));
      await tester.pumpAndSettle();
      if (mode == SendMode.ask) {
        await tester.tap(find.text(sendOf(store).confirm.action));
        await tester.pumpAndSettle();
      }
      expect(sets(sent), hasLength(1));
      expect(shown(tester), mode);
    });
  }

  group("going ahead, each other control keeps send: auto", () {
    testWidgets("the approval mode", (tester) async {
      final (:store, :sent) = await pumpOn(tester, "send_auto");
      final before = store.settings.value!;
      final (mode, words) = before.mode == ApprovalMode.auto
          ? (ApprovalMode.ask, askFirst)
          : (ApprovalMode.auto, goAhead);
      await tester.tap(find.widgetWithText(RawRadio<ApprovalMode>, words));
      await tester.pump();
      expect(sets(sent), [
        SetSettingsIntent(
          model: before.model,
          modelFixed: before.modelFixed,
          mode: mode,
          send: SendMode.auto,
          memory: before.memory,
        ),
      ]);
    });

    testWidgets("the model", (tester) async {
      final (:store, :sent) = await pumpOn(tester, "send_auto");
      final before = store.settings.value!;
      final model = store.models.value.firstWhere(
        (model) => model.id != before.model,
      );
      await tester.tap(find.byType(DropdownButton<String>));
      await tester.pumpAndSettle();
      // The open menu's, over the closed one's.
      await tester.tap(find.text(model.name).last);
      await tester.pumpAndSettle();
      expect(sets(sent), [
        SetSettingsIntent(
          model: model.id,
          modelFixed: true,
          mode: before.mode,
          send: SendMode.auto,
          memory: before.memory,
        ),
      ]);
    });

    testWidgets("the memory", (tester) async {
      final (:store, :sent) = await pumpOn(tester, "send_auto");
      final before = store.settings.value!;
      await tester.tap(find.text("Remember across chats"));
      await tester.pump();
      expect(sets(sent), [
        SetSettingsIntent(
          model: before.model,
          modelFixed: before.modelFixed,
          mode: before.mode,
          send: SendMode.auto,
          memory: !before.memory,
        ),
      ]);
    });
  });

  testWidgets("in ask mode too, it shows, and going ahead asks", (
    tester,
  ) async {
    final (:store, sent: _) = await pumpOn(tester, "mail_connected");
    await tester.tap(find.widgetWithText(RawRadio<ApprovalMode>, askFirst));
    await waitForSettings(
      tester,
      store,
      (settings) => settings.mode == ApprovalMode.ask,
    );

    await tester.tap(row(goAhead));
    await tester.pumpAndSettle();
    expect(find.text(sendOf(store).confirm.title), findsOne);
  });

  testWidgets("what still asks while the agent goes ahead stands under the "
      "approval mode's box, not in it, and goes with the choice", (
    tester,
  ) async {
    final (:store, sent: _) = await pumpOn(tester, "sandbox_off");
    final line = find.textContaining("so it still asks before each use");
    final box = find.byType(RadioGroup<ApprovalMode>);
    Finder option(String words) =>
        find.descendant(of: box, matching: find.text(words));
    if (store.settings.value!.mode != ApprovalMode.auto) {
      await tester.tap(option(goAhead));
    }
    await drawUntil(tester, () => line.evaluate().isNotEmpty, what: "the line");
    expect(find.descendant(of: box, matching: line), findsNothing);
    expect(
      tester.getTopLeft(line).dy,
      greaterThan(tester.getBottomLeft(box).dy),
    );
    expect(
      tester.getBottomLeft(line).dy,
      lessThan(tester.getTopLeft(find.text(sendOf(store).label)).dy),
    );

    await tester.tap(option(askFirst));
    await drawUntil(tester, () => line.evaluate().isEmpty, what: "no line");
  });

  testWidgets("from the keyboard, Space on a row chooses it", (tester) async {
    final (:store, sent: _) = await pumpOn(tester, "mail_connected");
    final words = find.descendant(
      of: row(goAhead),
      matching: find.text(goAhead),
    );
    Focus.of(tester.element(words)).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    expect(find.text(sendOf(store).confirm.title), findsOne);
  });
}
