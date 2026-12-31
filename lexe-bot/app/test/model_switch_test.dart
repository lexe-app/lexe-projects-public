import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/models.dart' show relativePrice;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/composer.dart' show sendMessage;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
import 'package:lexe_bot/widget/models.dart' show ModelPicker, pricesItem;

import 'fake.dart' show drawUntil;
import 'fixtures.dart' show TestStore, chatView;
import 'model_choice_test.dart'
    show
        canSend,
        choicePicker,
        draft,
        field,
        late,
        reads,
        send,
        switching,
        withChoices;
import 'model_setting_test.dart' show startOnFake;
import 'models_test.dart' show models;
import 'privacy_composer_test.dart' show showChat;
import 'privacy_settings_test.dart'
    show Account, edit, noRetentionClaims, press;

const bayId = "bay";
const bayName = "Bay Pro";
const warningTitle = "Switch this chat to Bay Pro?";
const memoryLine = "It can also include new shared memory.";
const directLine =
    "Whoever runs the model can read your next message. This home connects "
    "directly without checking the route.";
const unchecked = "Outside a TEE · Unchecked route";
const bayDone = "Switched to Bay Pro · $unchecked";
const teeChoice = rs.ModelChoiceOption(
  model: "glm-5.3",
  level: rs.PrivacyLevelView.tee,
  warns: false,
  seen: "on a checked route",
);

final cancel = find.widgetWithText(TextButton, "Cancel");
final confirm = find.widgetWithText(FilledButton, "Switch model");
final suppress = find.widgetWithText(CheckboxListTile, "Don’t show again");

rs.ModelChoiceOption bayOption(ClientStore store) =>
    store.chat.value!.modelChoices.singleWhere((o) => o.model == bayId);

Future<Account> openGarden(
  WidgetTester tester, {
  Size size = const Size(390, 844),
}) async {
  final app = await startOnFake(tester, scenario: "privacy_model_choice");
  final store = app.store;
  String? garden() => store.chats.value
      .where((chat) => chat.title == "A garden plan")
      .firstOrNull
      ?.id;
  await drawUntil(tester, () => garden() != null, what: "the garden chat");
  final id = garden()!;
  store.openChat(id);
  await drawUntil(
    tester,
    () =>
        store.chat.value?.id == id &&
        store.chat.value!.run == rs.RunView.idle &&
        store.chat.value!.modelChoices.any(
          (o) => o.model == bayId && o.warns,
        ) &&
        store.blocks.lastReply != null &&
        store.settings.value?.privacy?.inForce.teeOnly == false,
    within: late,
    what: "the garden’s history and available Bay Pro choice",
  );
  await showChat(tester, store, size);
  await tester.enterText(field, draft);
  await tester.pump();
  return app;
}

Future<void> openMenu(WidgetTester tester) async {
  await tester.tap(choicePicker);
  await tester.pumpAndSettle();
}

Future<void> selectBay(WidgetTester tester, {bool warns = true}) async {
  await openMenu(tester);
  final row = find.widgetWithText(MenuItemButton, bayName);
  await tester.ensureVisible(row);
  await tester.pump();
  await tester.tap(row);
  if (warns) {
    await tester.pumpAndSettle();
  } else {
    await tester.pump();
  }
}

rs.ChatView choiceView({
  required String model,
  rs.ModelSelectionTarget? target,
  List<rs.ModelChoiceOption> choices = const [teeChoice],
  rs.PrivacyLevelView level = rs.PrivacyLevelView.unchecked,
}) => rs.ChatView(
  id: chatView.id,
  home: chatView.home,
  title: chatView.title,
  model: model,
  modelChoices: choices,
  modelSelection: target == null
      ? null
      : rs.ModelSelectionView(
          model: model,
          target: target,
          outcome: const rs.DoneModelSelectionOutcome(),
        ),
  run: rs.RunView.idle,
  modelQuiet: false,
  pending: false,
  held: false,
  browser: false,
  level: level,
);

void main() {
  testWidgets("lists only the home’s rows with catalog names and reasons", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (:store, :sent) = await openGarden(tester);
    final options = store.chat.value!.modelChoices;
    final offered = bayOption(store);
    final disabled = options.firstWhere((option) => option.unavailable != null);
    final disabledName = store.modelName(disabled.model);
    expect(find.bySemanticsLabel(RegExp(r'^Model: ')), findsOne);
    expect(tester.getSize(choicePicker).height, greaterThanOrEqualTo(44));
    await openMenu(tester);
    final menu = find.byType(MenuItemButton);
    expect(menu, findsNWidgets(options.length + 1));
    expect(find.widgetWithText(MenuItemButton, pricesItem), findsOne);
    for (final (index, option) in options.indexed) {
      expect(
        find.descendant(
          of: menu.at(index),
          matching: find.text(store.modelName(option.model)),
        ),
        findsOne,
      );
      expect(tester.getSize(menu.at(index)).height, greaterThanOrEqualTo(44));
    }
    final bay = find.widgetWithText(MenuItemButton, bayName);
    final price = store.models.value.singleWhere((m) => m.id == offered.model);
    expect(
      find.descendant(of: bay, matching: find.text(relativePrice(price)!)),
      findsNothing,
    );
    expect(find.bySemanticsLabel(RegExp(unchecked)), findsWidgets);
    final unavailable = find.widgetWithText(MenuItemButton, disabledName);
    expect(tester.widget<MenuItemButton>(unavailable).onPressed, isNull);
    expect(
      find.descendant(
        of: unavailable,
        matching: find.text(disabled.unavailable!),
      ),
      findsOne,
    );
    await tester.tap(unavailable);
    await tester.pump();
    expect(find.text(warningTitle), findsNothing);
    expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
    noRetentionClaims();
    semantics.dispose();
  });

  testWidgets(
    "uses each option’s exposure and availability without catalog guesses",
    (tester) async {
      final (:store, sent: _) = await openGarden(tester);
      final view = store.chat.value!;
      store.chat.value = withChoices(view, const [
        rs.ModelChoiceOption(
          model: "listed-tee",
          level: rs.PrivacyLevelView.tee,
          warns: false,
          seen: "tee",
        ),
        rs.ModelChoiceOption(
          model: "listed-outside",
          level: rs.PrivacyLevelView.zdr,
          warns: true,
          seen: "outside",
        ),
        rs.ModelChoiceOption(model: "no-report", warns: false),
      ]);
      await tester.pump();
      await openMenu(tester);
      expect(find.byType(MenuItemButton), findsNWidgets(4));
      for (final (id, label) in [
        ("listed-tee", "In a TEE"),
        ("listed-outside", "Outside a TEE"),
        ("no-report", "Exposure unknown"),
      ]) {
        expect(
          find.descendant(
            of: find.widgetWithText(MenuItemButton, id),
            matching: find.text(label),
          ),
          findsOne,
        );
      }
      expect(find.text("Unavailable on this home."), findsOne);
      noRetentionClaims();
    },
  );

  for (final skip in [false, true]) {
    testWidgets(
      "keeps the draft and records a direct switch with suppression $skip",
      (tester) async {
        final semantics = tester.ensureSemantics();
        final (:store, :sent) = await openGarden(tester);
        final chat = store.chat.value!.id;
        final option = bayOption(store);
        final blocks = [
          for (final key in store.blocks.keys) store.blocks[key].value,
        ];
        await selectBay(tester);
        expect(find.text(warningTitle), findsOne);
        expect(find.text(directLine), findsOne);
        expect(find.text(memoryLine), findsNothing);
        expect(find.text("Switching back can’t undo what you send."), findsOne);
        expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
        noRetentionClaims();

        await press(tester, suppress);
        await tester.tap(cancel);
        await tester.pumpAndSettle();
        expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
        expect(find.text(draft), findsOne);
        await selectBay(tester);
        expect(tester.widget<CheckboxListTile>(suppress).value, isFalse);
        if (skip) await press(tester, suppress);
        await tester.tap(confirm);
        await tester.pump();
        expect(sent.whereType<rs.ChooseModelIntent>(), [
          rs.ChooseModelIntent(
            chat: chat,
            model: bayId,
            seen: option.seen!,
            warning: skip
                ? rs.ModelChoiceWarning.confirmedAndSuppress
                : rs.ModelChoiceWarning.confirmed,
          ),
        ]);
        await drawUntil(
          tester,
          () =>
              store.chat.value?.modelSelection?.outcome
                  is rs.PendingModelSelectionOutcome &&
              !canSend(tester),
          within: late,
          what: "the pending switch in the composer",
        );
        expect(find.text(switching), findsOne);
        expect(
          sendMessage(store, chat: chat, opening: null, text: draft),
          isFalse,
        );
        expect(sent.whereType<rs.SendIntent>(), isEmpty);
        await drawUntil(
          tester,
          () =>
              store.chat.value?.model == bayId &&
              store.chat.value?.level == rs.PrivacyLevelView.unchecked &&
              canSend(tester) &&
              (skip
                  ? (store.chat.value?.modelSelection == null &&
                        store.settings.value?.privacy?.inForce.warnOnSwitch ==
                            false)
                  : store.chat.value?.modelSelection?.outcome
                        is rs.DoneModelSelectionOutcome),
          within: late,
          what: "the recorded model and re-enabled Send",
        );
        await tester.pumpAndSettle();
        if (!skip) reads(tester, bayDone);
        expect(find.text(draft), findsOne);
        expect([
          for (final key in store.blocks.keys) store.blocks[key].value,
        ], blocks);
        expect(sent.whereType<rs.SelectModelIntent>(), isEmpty);
        expect(sent.whereType<rs.SetModelIntent>(), isEmpty);
        expect(sent.whereType<rs.SendIntent>(), isEmpty);
        noRetentionClaims();

        await tester.tap(
          find.byTooltip(
            "Who can read this chat: You, and whoever runs the model",
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text("Who can read this chat"), findsOne);
        expect(
          find.text(
            skip
                ? "This chat is recorded as outside a TEE, so its history may have been read there."
                : "This chat was switched to a model outside a TEE. Messages sent since then carry its history there.",
          ),
          findsOne,
        );
        expect(
          find.text(
            "That includes attachments, summaries, tool results and any memories quoted in them.",
          ),
          findsOne,
        );
        expect(
          find.text(
            "Switching to a TEE model or relocking can’t undo earlier sharing.",
          ),
          findsOne,
        );
        noRetentionClaims();
        await tester.tap(find.widgetWithText(TextButton, "Close"));
        await tester.pumpAndSettle();
        await tester.tap(send);
        await tester.pump();
        expect(sent.whereType<rs.SendIntent>(), [
          rs.SendIntent(chat: chat, text: draft),
        ]);
        expect(find.text(bayDone), findsNothing);
        semantics.dispose();
      },
    );
  }

  testWidgets("a TEE switch names its route while the lock keeps the history", (
    tester,
  ) async {
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.apply(
      const rs.ModelsUpdate(
        models: [
          ...models,
          rs.ModelView(
            id: bayId,
            name: bayName,
            default_: false,
            seesImages: false,
            level: rs.PrivacyLevelView.zdr,
          ),
        ],
      ),
    );
    // The laptop fake only offers an unchecked route. Supply the views a
    // home sends when it offers a checked route again after an earlier switch.
    t.apply(
      rs.ChatUpdate(
        chat: choiceView(
          model: teeChoice.model,
          level: rs.PrivacyLevelView.tee,
          choices: const [
            rs.ModelChoiceOption(
              model: bayId,
              level: rs.PrivacyLevelView.unchecked,
              warns: false,
              seen: "on a direct route",
            ),
          ],
        ),
      ),
    );
    await showChat(tester, t.store, const Size(390, 844));
    await selectBay(tester, warns: false);
    expect(t.dispatched.whereType<rs.ChooseModelIntent>().single.model, bayId);
    t.apply(
      rs.ChatUpdate(
        chat: choiceView(
          model: bayId,
          target: rs.ModelSelectionTarget.zdrConfirmed,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text("Switched to Bay Pro"), findsOne);

    await openMenu(tester);
    await tester.tap(find.widgetWithText(MenuItemButton, "GLM 5.3"));
    await tester.pump();
    expect(
      t.dispatched.whereType<rs.ChooseModelIntent>().last,
      const rs.ChooseModelIntent(
        chat: "a",
        model: "glm-5.3",
        seen: "on a checked route",
        warning: rs.ModelChoiceWarning.none,
      ),
    );

    final done = choiceView(
      model: teeChoice.model,
      target: rs.ModelSelectionTarget.tee,
    );
    t.apply(rs.ChatUpdate(chat: done));
    await tester.pumpAndSettle();
    expect(find.text("Switched to GLM 5.3 · In a TEE"), findsOne);
    await tester.tap(
      find.byTooltip("Who can read this chat: You, and whoever runs the model"),
    );
    await tester.pumpAndSettle();
    expect(
      find.text(
        "This chat is recorded as outside a TEE, so its history may have been read there.",
      ),
      findsOne,
    );
    await tester.tap(find.widgetWithText(TextButton, "Close"));
    await tester.pumpAndSettle();

    t.apply(rs.ChatUpdate(chat: withChoices(done, [])));
    await tester.pumpAndSettle();
    expect(find.text("Switched to GLM 5.3"), findsOne);
    expect(find.text("Switched to GLM 5.3 · In a TEE"), findsNothing);
  });

  testWidgets("a chat opens without a notice for an existing completion", (
    tester,
  ) async {
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.apply(const rs.ModelsUpdate(models: models));
    t.apply(
      rs.ChatUpdate(
        chat: choiceView(
          model: teeChoice.model,
          target: rs.ModelSelectionTarget.tee,
        ),
      ),
    );
    await showChat(tester, t.store, const Size(390, 844));
    expect(choicePicker, findsOne);
    expect(find.byTooltip("Model: GLM 5.3"), findsOne);
    expect(find.textContaining("Switched to GLM 5.3"), findsNothing);
  });

  testWidgets("sends none with Bay Pro’s snapshot when warnings are off", (
    tester,
  ) async {
    final app = await openGarden(tester);
    final (:store, :sent) = app;
    const change = rs.WarnOnSwitchPrivacyChangeView(value: false);
    await edit(tester, app, change, () async {
      store.setPrivacy(store.settings.value!.privacy!, change);
    });
    await drawUntil(tester, () => !bayOption(store).warns, within: late);
    final option = bayOption(store);
    final chat = store.chat.value!.id;
    await selectBay(tester, warns: false);
    expect(find.text(warningTitle), findsNothing);
    expect(sent.whereType<rs.ChooseModelIntent>(), [
      rs.ChooseModelIntent(
        chat: chat,
        model: bayId,
        seen: option.seen!,
        warning: rs.ModelChoiceWarning.none,
      ),
    ]);
  });

  testWidgets("names new shared memory when the effective setting grants it", (
    tester,
  ) async {
    final app = await openGarden(tester);
    final store = app.store;
    const change = rs.NonTeeMemoryPrivacyChangeView(value: true);
    await edit(tester, app, change, () async {
      store.setPrivacy(store.settings.value!.privacy!, change);
    });
    await drawUntil(
      tester,
      () => store.settings.value?.privacy?.inForce.nonTeeMemoryAllowed == true,
      within: late,
      what: "effective shared-memory permission",
    );
    await selectBay(tester);
    expect(find.text(memoryLine), findsOne);
  });

  for (final what in ["chat", "option", "snapshot", "lock"]) {
    testWidgets("discards the open warning when its $what changes", (
      tester,
    ) async {
      final (:store, :sent) = await openGarden(tester);
      final view = store.chat.value!;
      final option = bayOption(store);
      await selectBay(tester);
      expect(find.text(warningTitle), findsOne);
      await press(tester, suppress);
      switch (what) {
        case "chat":
          store.openChat(null);
        case "option":
          store.chat.value = withChoices(
            view,
            view.modelChoices.where((o) => o.model != bayId).toList(),
          );
        case "snapshot":
          store.chat.value = withChoices(view, [
            for (final o in view.modelChoices)
              if (o.model != bayId)
                o
              else
                rs.ModelChoiceOption(
                  model: o.model,
                  level: o.level,
                  warns: o.warns,
                  seen: "another snapshot",
                ),
          ]);
        case "lock":
          store.setPrivacy(
            store.settings.value!.privacy!,
            const rs.TeeOnlyPrivacyChangeView(value: true),
          );
      }
      await drawUntil(
        tester,
        () =>
            find.text(warningTitle).evaluate().isEmpty &&
            (what != "lock" ||
                store.settings.value?.privacy?.inForce.teeOnly == true),
        within: late,
        what: "the invalidated warning to close",
      );
      expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
      expect(store.drafts[view.id], draft);
      if (what == "option" || what == "snapshot") {
        store.chat.value = view;
        await tester.pump();
        await selectBay(tester);
        expect(bayOption(store), option);
        expect(tester.widget<CheckboxListTile>(suppress).value, isFalse);
      }
    });
  }

  final newChatPicker = find.byType(ModelPicker);
  for (final (label, picker) in [
    ("model", choicePicker),
    ("new chat model", newChatPicker),
    ("effort", find.byType(EffortPicker)),
  ]) {
    for (final scale in [1.0, 3.1]) {
      testWidgets(
        "keeps the $label menu above the rising keyboard at $scale text",
        (tester) async {
          const height = 844.0;
          const size = Size(390, height);
          final ClientStore store;
          if (picker == newChatPicker) {
            final account = TestStore()..signIn();
            account.apply(rs.ModelsUpdate(models: models));
            store = account.store;
            addTearDown(tester.view.resetPhysicalSize);
            await showChat(tester, store, size);
          } else {
            store = (await openGarden(tester, size: size)).store;
          }
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          addTearDown(tester.view.resetViewInsets);
          if (picker == newChatPicker) await tester.enterText(field, draft);
          await tester.showKeyboard(field);
          final text = tester.state<EditableTextState>(
            find.byType(EditableText),
          );
          final render = text.renderEditable;
          final point = render.getLocalRectForCaret(
            const TextPosition(offset: 1),
          );
          await tester.longPressAt(render.localToGlobal(point.center));
          await tester.pumpAndSettle();
          expect(text.selectionOverlay?.handlesAreVisible, isTrue);
          final selection = text.textEditingValue.selection;
          await tester.tap(picker);
          await tester.pump();
          expect(text.selectionOverlay?.handlesAreVisible ?? false, isFalse);
          expect(text.selectionOverlay?.toolbarIsVisible ?? false, isFalse);
          expect(text.textEditingValue.selection, selection);

          final last = label == "model"
              ? find.widgetWithText(MenuItemButton, bayName)
              : find.byType(MenuItemButton).last;
          final scroll = find.ancestor(
            of: last,
            matching: find.byType(Scrollable),
          );
          final panel = find
              .ancestor(of: scroll, matching: find.byType(Material))
              .first;
          for (final inset in [80.0, 200.0, 320.0]) {
            tester.view.viewInsets = FakeViewPadding(
              bottom: inset * tester.view.devicePixelRatio,
            );
            await tester.pump();
            expect(
              tester.getRect(panel).bottom,
              lessThanOrEqualTo(height - inset),
            );
          }
          await tester.pumpAndSettle();
          expect(tester.getRect(panel).bottom, lessThanOrEqualTo(height - 320));

          if (label == "model") {
            for (final option in store.chat.value!.modelChoices) {
              final name = store.modelName(option.model);
              final text = find.descendant(
                of: find.widgetWithText(MenuItemButton, name),
                matching: find.text(name),
              );
              expect(
                tester.renderObject<RenderParagraph>(text).didExceedMaxLines,
                isFalse,
              );
            }
          }
          await tester.ensureVisible(last);
          await tester.pumpAndSettle();
          expect(last.hitTestable(), findsOne);

          // Reopen with the keyboard already up and check the first frame.
          await tester.tap(picker);
          await tester.pumpAndSettle();
          expect(find.byType(MenuItemButton), findsNothing);
          await tester.tap(picker);
          await tester.pump();
          expect(tester.getRect(panel).bottom, lessThanOrEqualTo(height - 320));

          await tester.ensureVisible(last);
          await tester.pumpAndSettle();
          expect(last.hitTestable(), findsOne);
          if (label == "model") {
            expect(
              find.descendant(of: last, matching: find.text(bayName)),
              findsOne,
            );
            await tester.tap(last);
            await tester.pumpAndSettle();
            expect(find.text(warningTitle), findsOne);
            expect(text.selectionOverlay?.handlesAreVisible ?? false, isFalse);
            expect(text.selectionOverlay?.toolbarIsVisible ?? false, isFalse);
          }
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }

  for (final scale in [1.0, 3.1]) {
    testWidgets(
      "fits the phone warning above the keyboard at text scale $scale",
      (tester) async {
        final (:store, :sent) = await openGarden(
          tester,
          size: const Size(320, 780),
        );
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await tester.showKeyboard(field);
        tester.view.viewInsets = FakeViewPadding(
          bottom: 300 * tester.view.devicePixelRatio,
        );
        addTearDown(tester.view.resetViewInsets);
        await tester.pumpAndSettle();
        await selectBay(tester);
        expect(find.text(warningTitle), findsOne);
        expect(tester.takeException(), isNull);
        final lastSentence = find.text(
          "Switching back can’t undo what you send.",
        );
        final scrollbar = find.descendant(
          of: find.byType(Dialog),
          matching: find.byType(Scrollbar),
        );
        expect(tester.widget<Scrollbar>(scrollbar).thumbVisibility, isTrue);
        if (scale > 1) {
          expect(lastSentence.hitTestable(), findsNothing);
          expect(confirm.hitTestable(), findsNothing);
        }
        await tester.ensureVisible(lastSentence);
        await tester.pumpAndSettle();
        expect(lastSentence.hitTestable(), findsOne);
        await tester.ensureVisible(suppress);
        await tester.pumpAndSettle();
        expect(suppress.hitTestable(), findsOne);
        expect(tester.getSize(suppress).height, greaterThanOrEqualTo(44));
        for (final control in [cancel, confirm]) {
          await tester.ensureVisible(control);
          await tester.pumpAndSettle();
          expect(control.hitTestable(), findsOne);
          final size = tester.getSize(control);
          expect(size.width, greaterThanOrEqualTo(44));
          expect(size.height, greaterThanOrEqualTo(44));
        }
        if (scale > 1) {
          expect(
            tester.getRect(cancel).bottom,
            lessThan(tester.getRect(confirm).top),
          );
        }
        expect(tester.takeException(), isNull);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(find.text(warningTitle), findsNothing);
        expect(store.drafts[store.chat.value!.id], draft);
        expect(sent.whereType<rs.ChooseModelIntent>(), isEmpty);
      },
    );
  }
}
