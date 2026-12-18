// Settings' switch for mail and invites sent without asking, over the fake:
// `send_auto` has it on, `mail_connected` off. Turning it on asks first, as
// for an act that can't be undone, and turning it off doesn't. Each other
// control of the group keeps it as shown.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ApprovalMode, Intent, SendMode, SendView, SetSettingsIntent;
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
    final client = AppClient.fake(scenario: scenario, takesPayment: true);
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

/// The switch's row.
Finder row(SendView send) => find.ancestor(
  of: find.text(send.label),
  matching: find.byType(SwitchListTile),
);

/// The switch's value, as drawn.
bool shown(WidgetTester tester, SendView send) =>
    tester.widget<SwitchListTile>(row(send)).value;

/// The `set_settings` intents sent.
List<SetSettingsIntent> sets(List<Intent> sent) =>
    sent.whereType<SetSettingsIntent>().toList();

void main() {
  for (final (scenario, on) in [
    ("mail_connected", false),
    ("send_auto", true),
  ]) {
    testWidgets("$scenario: the row has the view's label and detail, under "
        "the approval mode, and is ${on ? "on" : "off"}, as a screen reader "
        "says too", (tester) async {
      final semantics = tester.ensureSemantics();
      final (:store, sent: _) = await pumpOn(tester, scenario);
      final send = sendOf(store);
      expect(send.mode, on ? SendMode.auto : SendMode.ask);
      expect(row(send), findsOne);
      expect(
        find.descendant(of: row(send), matching: find.text(send.detail)),
        findsOne,
      );
      expect(shown(tester, send), on);
      expect(tester.widget<SwitchListTile>(row(send)).onChanged, isNotNull);

      // Directly under the mode's choices, before "Remember across chats".
      double top(Finder finder) => tester.getTopLeft(finder).dy;
      final rowTop = top(row(send));
      expect(rowTop, greaterThan(top(find.text("Go ahead without asking"))));
      expect(rowTop, lessThan(top(find.text("Remember across chats"))));

      expect(
        tester.getSemantics(row(send)),
        isSemantics(
          label: "${send.label}\n${send.detail}",
          isToggled: on,
          isEnabled: true,
        ),
      );
      semantics.dispose();
    });
  }

  testWidgets("off, a tap asks first in the view's words, the act in the "
      "error color and Cancel focused; confirming sends send: auto with the "
      "rest as shown, and the switch follows the view", (tester) async {
    final (:store, :sent) = await pumpOn(tester, "mail_connected");
    final before = store.settings.value!;
    final send = before.send;
    await tester.tap(row(send));
    await tester.pumpAndSettle();

    final dialog = find.byType(AlertDialog);
    final confirm = send.confirm;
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
    await waitFor(tester, () => sendOf(store).mode == SendMode.auto);
    expect(shown(tester, sendOf(store)), true);
  });

  for (final (way, leave) in <(String, Future<void> Function(WidgetTester))>[
    ("Cancel", (tester) => tester.tap(find.text("Cancel"))),
    ("Enter", (tester) => tester.sendKeyEvent(LogicalKeyboardKey.enter)),
    ("Escape", (tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape)),
    ("a tap outside", (tester) => tester.tapAt(const Offset(8, 8))),
    ("the back button", (tester) => tester.binding.handlePopRoute()),
  ]) {
    testWidgets("off, leaving the question by $way sends nothing and leaves "
        "it off", (tester) async {
      final (:store, :sent) = await pumpOn(tester, "mail_connected");
      final send = sendOf(store);
      await tester.tap(row(send));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsOne);

      await leave(tester);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.byType(SettingsPage), findsOne);
      expect(sets(sent), isEmpty);
      expect(shown(tester, send), false);
    });
  }

  testWidgets("on, a tap sends send: ask at once, with the rest as shown and "
      "no question", (tester) async {
    final (:store, :sent) = await pumpOn(tester, "send_auto");
    final before = store.settings.value!;
    await tester.tap(row(before.send));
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
    await waitFor(tester, () => sendOf(store).mode == SendMode.ask);
    expect(shown(tester, sendOf(store)), false);
  });

  for (final (scenario, on) in [
    ("mail_connected", false),
    ("send_auto", true),
  ]) {
    testWidgets("$scenario: the switch shows the view, not the tap: while the "
        "view stays, so does the switch", (tester) async {
      final (:store, :sent) = await pumpOn(tester, scenario, writes: false);
      final send = sendOf(store);
      await tester.tap(row(send));
      await tester.pumpAndSettle();
      if (!on) {
        await tester.tap(find.text(send.confirm.action));
        await tester.pumpAndSettle();
      }
      expect(sets(sent), hasLength(1));
      expect(shown(tester, send), on);
    });
  }

  group("with it on, each other control keeps send: auto", () {
    testWidgets("the approval mode", (tester) async {
      final (:store, :sent) = await pumpOn(tester, "send_auto");
      final before = store.settings.value!;
      final (mode, choice) = before.mode == ApprovalMode.auto
          ? (ApprovalMode.ask, "Ask me first")
          : (ApprovalMode.auto, "Go ahead without asking");
      await tester.tap(find.text(choice));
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
      await tester.tap(find.byType(DropdownButton<String?>));
      await tester.pumpAndSettle();
      // The open menu's, over the closed one's.
      await tester.tap(find.text(model.name).last);
      await tester.pumpAndSettle();
      expect(sets(sent), [
        SetSettingsIntent(
          model: model.id,
          modelFixed: before.modelFixed,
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

  testWidgets("in ask mode too, it shows, and turning it on asks", (
    tester,
  ) async {
    final (:store, sent: _) = await pumpOn(tester, "mail_connected");
    await tester.tap(find.text("Ask me first"));
    await waitFor(tester, () => store.settings.value!.mode == ApprovalMode.ask);

    final send = sendOf(store);
    expect(tester.widget<SwitchListTile>(row(send)).onChanged, isNotNull);
    await tester.tap(row(send));
    await tester.pumpAndSettle();
    expect(find.text(send.confirm.title), findsOne);
  });

  testWidgets("from the keyboard, Space on the row asks", (tester) async {
    final (:store, sent: _) = await pumpOn(tester, "mail_connected");
    final send = sendOf(store);
    Focus.of(tester.element(find.text(send.label))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    expect(find.text(send.confirm.title), findsOne);
  });
}
