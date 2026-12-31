// The client can refuse a send, so check what the composer dispatches
// as well as what the fake answers.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/model_switch.dart' show ChatModelPicker;
import 'package:lexe_bot/widget/models.dart' show ModelPicker;

import 'composer_test.dart' show desktop;
import 'fake.dart' show drawUntil;
import 'free_models_test.dart' show direct;
import 'model_setting_test.dart' show startOnFake;

const switching = "Switching model…";
const refused = "That model isn't available.";
const changed = "The chat changed since you chose a model. Choose again.";
const draft = "My draft";
const late = Duration(seconds: 30);
const pending = rs.PendingModelSelectionOutcome();
const refusal = rs.RefusedModelSelectionOutcome(message: refused);

final picker = find.byType(ModelPicker);
final choicePicker = find.byType(ChatModelPicker);
final spinner = find.descendant(
  of: choicePicker,
  matching: find.byType(Spinner),
);
final send = find.widgetWithIcon(IconButton, LxIcons.send);
final field = find.byType(TextField);

bool canSend(WidgetTester tester) =>
    tester.widget<IconButton>(send).onPressed != null;

Future<void> mount(WidgetTester tester, ClientStore store) => tester.pumpWidget(
  MaterialApp(
    theme: LxTheme.light(),
    home: Scaffold(
      body: Composer(
        key: UniqueKey(),
        store: store,
        chat: store.chat.value!.id,
        run: null,
      ),
    ),
  ),
);

Future<({ClientStore store, List<rs.Intent> sent, String chat})> open(
  WidgetTester tester,
  String scenario,
) async {
  final (:store, :sent) = await startOnFake(tester, scenario: scenario);
  String? trip() => store.chats.value
      .where((c) => c.title == "Three days in Lisbon")
      .firstOrNull
      ?.id;
  await drawUntil(tester, () => trip() != null, what: "the Lisbon chat");
  final chat = trip()!;
  store.openChat(chat);
  await drawUntil(
    tester,
    () =>
        store.chat.value?.id == chat &&
        store.chat.value?.run == rs.RunView.idle &&
        (scenario == "connections_none" ||
            store.chat.value?.modelSelectionSeen != null) &&
        store.models.value.any((m) => m.id == "glm-5.3"),
    what: "the open chat and its models",
    within: late,
  );
  await mount(tester, store);
  await tester.enterText(field, draft);
  await tester.pump();
  expect(canSend(tester), isTrue);
  return (store: store, sent: sent, chat: chat);
}

Future<void> choose(WidgetTester tester) async {
  await tester.tap(choicePicker.evaluate().isNotEmpty ? choicePicker : picker);
  await tester.pumpAndSettle();
  await tester.tap(find.widgetWithText(MenuItemButton, "GLM 5.3"));
  await tester.pump();
}

rs.ChatView withChoices(rs.ChatView chat, List<rs.ModelChoiceOption> options) =>
    rs.ChatView(
      id: chat.id,
      home: chat.home,
      title: chat.title,
      model: chat.model,
      recordedModel: chat.recordedModel,
      effort: chat.effort,
      askedEffort: chat.askedEffort,
      modelSelectionSeen: chat.modelSelectionSeen,
      modelChoices: options,
      modelSelection: chat.modelSelection,
      run: chat.run,
      waitingSince: chat.waitingSince,
      modelQuiet: chat.modelQuiet,
      cost: chat.cost,
      pending: chat.pending,
      held: chat.held,
      browser: chat.browser,
      bot: chat.bot,
      level: chat.level,
    );

void reads(WidgetTester tester, String line) {
  final node = tester.getSemantics(find.text(line));
  expect(node.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
}

Future<void> waitForChoice(
  WidgetTester tester,
  ClientStore store,
  rs.ModelSelectionOutcome outcome,
) => drawUntil(
  tester,
  () =>
      store.chat.value?.modelSelection?.outcome == outcome &&
      spinner.evaluate().isNotEmpty == (outcome == pending),
  what: "the picker at $outcome",
  within: late,
);

void main() {
  for (final (why, scenario) in [
    ("without a snapshot", "connections_none"),
    ("for a non-TEE target with a snapshot", "model_choice_slow"),
  ]) {
    testWidgets("sends only SetModel $why", (tester) async {
      final (:store, :sent, :chat) = await open(tester, scenario);
      if (scenario == "connections_none") {
        expect(store.chat.value!.modelSelectionSeen, isNull);
      } else {
        // A home can send only the legacy snapshot.
        store.chat.value = withChoices(store.chat.value!, []);
        store.models.value = [direct];
        await tester.pump();
      }
      await choose(tester);
      await drawUntil(tester, () => store.chat.value?.model == "glm-5.3");
      expect(sent.whereType<rs.SetModelIntent>(), [
        rs.SetModelIntent(chat: chat, model: "glm-5.3"),
      ]);
      expect(sent.whereType<rs.SelectModelIntent>(), isEmpty);
      expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
    });
  }

  testWidgets("sends SelectModel with only the legacy snapshot", (
    tester,
  ) async {
    final (:store, :sent, :chat) = await open(tester, "model_choice_slow");
    final view = store.chat.value!;
    store.chat.value = withChoices(view, []);
    await tester.pump();
    await choose(tester);
    expect(sent.whereType<rs.SelectModelIntent>(), [
      rs.SelectModelIntent(
        chat: chat,
        model: "glm-5.3",
        seen: view.modelSelectionSeen!,
      ),
    ]);
    expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
  });

  for (final (name, outcome, line) in const [
    ("done", rs.DoneModelSelectionOutcome(), null),
    ("refused", refusal, refused),
    ("changed", rs.ChangedModelSelectionOutcome(), changed),
  ]) {
    final scenario = line == refused
        ? "model_choice_refused"
        : "model_choice_slow";

    testWidgets("holds the draft until another press after $name", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final (:store, :sent, :chat) = await open(tester, scenario);
      final original = tester.widget<ChatModelPicker>(choicePicker);
      final option = original.options.singleWhere((o) => o.model == "glm-5.3");
      await choose(tester);
      await waitForChoice(tester, store, pending);
      reads(tester, switching);
      expect(find.bySemanticsLabel("Model: GLM 5.3\nLoading"), findsOne);
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);
      await tester.tap(choicePicker);
      await tester.pump();
      expect(find.byType(MenuItemButton), findsNothing);
      // A row tapped before the picker closed can still deliver its pick.
      original.onSelected(option);
      expect(canSend(tester), isFalse);
      await tester.tap(send);
      await tester.showKeyboard(field);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(sent.whereType<rs.SendIntent>(), isEmpty);
      expect(find.text(draft), findsOne);

      if (line == changed) {
        store.dispatch(rs.RenameIntent(chat: chat, title: "During the switch"));
      }
      await waitForChoice(tester, store, outcome);
      expect(sent.whereType<rs.ChooseModelIntent>(), [
        rs.ChooseModelIntent(
          chat: chat,
          model: "glm-5.3",
          seen: option.seen!,
          warning: rs.ModelChoiceWarning.none,
        ),
      ]);
      expect(sent.whereType<rs.SelectModelIntent>(), isEmpty);
      expect(sent.whereType<rs.SetModelIntent>(), isEmpty);
      expect(find.text(switching), findsNothing);
      if (line == null) {
        reads(tester, "Switched to GLM 5.3 · In a TEE");
        expect(store.chat.value!.model, "glm-5.3");
        expect(find.byTooltip("Model: GLM 5.3"), findsOne);
        store.dispatch(rs.RenameIntent(chat: chat, title: "After the switch"));
        await waitForChoice(
          tester,
          store,
          const rs.ChangedModelSelectionOutcome(),
        );
        expect(find.text(changed), findsNothing);
      } else {
        reads(tester, line);
        expect(
          tester.widget<ChatModelPicker>(choicePicker).model,
          original.model,
        );
      }
      expect(sent.whereType<rs.SendIntent>(), isEmpty);
      expect(find.text(draft), findsOne);
      expect(canSend(tester), isTrue);
      if (line == null) {
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      } else {
        await tester.tap(send);
      }
      await tester.pump();
      expect(sent.whereType<rs.SendIntent>(), [
        rs.SendIntent(chat: chat, text: draft),
      ]);
      expect(find.text(draft), findsNothing);
      expect(find.text(refused), findsNothing);
      expect(find.text(changed), findsNothing);
      semantics.dispose();
    }, variant: desktop);

    if (line == null) continue;
    testWidgets("doesn't repeat $name on another visit", (tester) async {
      final (:store, :chat, sent: _) = await open(tester, scenario);
      await choose(tester);
      await waitForChoice(tester, store, pending);
      if (line == changed) {
        store.dispatch(rs.RenameIntent(chat: chat, title: "New title"));
      }
      await waitForChoice(tester, store, outcome);
      expect(find.text(line), findsOne);
      store.openChat(null);
      await drawUntil(tester, () => store.chat.value == null);
      store.openChat(chat);
      await waitForChoice(tester, store, outcome);
      expect(find.text(line), findsNothing);
      await mount(tester, store);
      expect(store.chat.value!.modelSelection!.outcome, outcome);
      expect(find.text(line), findsNothing);
      expect(find.text(draft), findsOne);
    });
  }

  testWidgets("leaving a chat clears its completed switch notice", (
    tester,
  ) async {
    final (:store, :chat, sent: _) = await open(tester, "model_choice_slow");
    const done = rs.DoneModelSelectionOutcome();
    final notice = find.text("Switched to GLM 5.3 · In a TEE");
    await choose(tester);
    await waitForChoice(tester, store, done);
    expect(notice, findsOne);

    final other = store.chats.value.firstWhere((item) => item.id != chat);
    store.openChat(other.id);
    await drawUntil(tester, () => store.chat.value?.id == other.id);
    expect(notice, findsNothing);
    await mount(tester, store);
    store.openChat(chat);
    await waitForChoice(tester, store, done);
    expect(store.chat.value?.id, chat);
    await mount(tester, store);
    expect(notice, findsNothing);
  });

  testWidgets("retrying the same model clears the old refusal", (tester) async {
    final (:store, :sent, chat: _) = await open(tester, "model_choice_refused");
    await choose(tester);
    await waitForChoice(tester, store, refusal);
    expect(find.text(refused), findsOne);

    final choice = tester.widget<ChatModelPicker>(choicePicker);
    choice.onSelected(choice.options.singleWhere((o) => o.model == "glm-5.3"));
    await tester.pump();
    expect(sent.whereType<rs.ChooseModelIntent>(), hasLength(2));
    expect(find.text(refused), findsNothing);
    await waitForChoice(tester, store, pending);
    await waitForChoice(tester, store, refusal);
    expect(find.text(refused), findsOne);
  });

  testWidgets("opening during a switch holds Send until the answer", (
    tester,
  ) async {
    final (:store, :sent, chat: _) = await open(tester, "model_choice_refused");
    await choose(tester);
    await waitForChoice(tester, store, pending);
    await mount(tester, store);
    expect(find.text(switching), findsOne);
    expect(spinner, findsOne);
    expect(canSend(tester), isFalse);
    await tester.tap(send);
    await tester.showKeyboard(field);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await waitForChoice(tester, store, refusal);
    expect(canSend(tester), isTrue);
    expect(find.text(refused), findsNothing);
    expect(find.text(draft), findsOne);
    expect(sent.whereType<rs.SendIntent>(), isEmpty);
  }, variant: desktop);
}
