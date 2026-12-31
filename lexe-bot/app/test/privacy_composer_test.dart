import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/models.dart' show ModelPicker;

import 'composer_test.dart' show desktop;
import 'edit_message_test.dart' as editing;
import 'fake.dart' show drawUntil;
import 'fixtures.dart' show TestStore, homeAt, homes, suggestions;
import 'model_choice_test.dart'
    show canSend, choicePicker, draft, field, picker, send;
import 'model_setting_test.dart' show showNewChat;
import 'privacy_settings_test.dart'
    show Account, account, bay, edit, lateReply, lock, press, unlock;
import 'welcome_test.dart' show pumpNewChat;

final settingsLink = find.text("Turn off TEE models only");
final prompt = find.text("Choose a TEE model");

Future<void> showChat(WidgetTester tester, ClientStore store, Size size) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: store)),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> heldDraft(WidgetTester tester, Account app) async {
  await tester.enterText(field, draft);
  await tester.pump();
  expect(canSend(tester), isFalse);
  await tester.tap(send);
  await tester.showKeyboard(field);
  await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  await tester.pump();
  expect(app.sent.whereType<rs.SendIntent>(), isEmpty);
  expect(app.sent.whereType<rs.SendFromOpeningIntent>(), isEmpty);
  expect(find.text(draft), findsOne);
}

Future<void> openWeekend(WidgetTester tester, ClientStore store) async {
  String? chat() => store.chats.value
      .where((c) => c.title == "Weekend plans")
      .firstOrNull
      ?.id;
  await drawUntil(tester, () => chat() != null, what: "Weekend plans");
  store.openChat(chat()!);
  await drawUntil(
    tester,
    () =>
        store.chat.value?.recordedModel == "bay" &&
        store.chat.value?.modelSelectionSeen != null &&
        store.chat.value?.run == rs.RunView.idle,
    what: "the logged choice in Weekend plans",
    within: lateReply,
  );
}

Future<Account> weekend(WidgetTester tester, Size size) async {
  final app = await account(tester);
  await openWeekend(tester, app.store);
  await showChat(tester, app.store, size);
  expect(
    find.text("This model runs outside a TEE. TEE models only is on."),
    findsOne,
  );
  expect(prompt, findsOne);
  expect(settingsLink, findsOne);
  await heldDraft(tester, app);
  return app;
}

void main() {
  testWidgets("keeps a second pick local while remembering the first", (
    tester,
  ) async {
    final (:store, :sent) = await account(tester, "privacy_stacked");
    final errors = <String>[];
    final notices = store.errors.listen((error) => errors.add(error.message));
    addTearDown(notices.cancel);
    await tester.pumpWidget(LexeBotApp(store: store));
    await drawUntil(tester, () => picker.evaluate().isNotEmpty);
    expect(store.privacyControls!.inForce.teeOnly, isFalse);

    Future<void> pick(String name) async {
      await tester.tap(picker);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(MenuItemButton, name));
      await tester.pump();
    }

    const first = rs.LastUsedModelChoiceView(model: "glm-5.3");
    final seen = store.privacyControls!.seen;
    await pick("GLM 5.3");
    await drawUntil(
      tester,
      () =>
          store.privacyControls?.asked.unlockedModel == first &&
          store.privacyControls?.lastEdit?.outcome ==
              rs.PrivacyEditOutcome.pending,
      within: lateReply,
      what: "the queued first pick",
    );
    await pick("Kimi K3.1 Pro");
    await drawUntil(
      tester,
      () => tester.widget<ModelPicker>(picker).model == "kimi-k3.1-pro",
      what: "the second pick in the composer",
    );
    expect(
      store.privacyControls!.lastEdit?.outcome,
      rs.PrivacyEditOutcome.pending,
    );

    await drawUntil(
      tester,
      () => store.privacyControls?.unlockedModel == first,
      within: lateReply,
      what: "the first pick confirmed as the default",
    );
    expect(
      errors,
      isNot(contains("Wait for the last privacy change to finish.")),
    );
    expect(sent.whereType<rs.SetPrivacyIntent>(), [
      rs.SetPrivacyIntent(
        seen: seen,
        change: const rs.UnlockedModelPrivacyChangeView(value: first),
      ),
    ]);

    final composer = find.byType(Composer);
    await tester.enterText(
      find.descendant(of: composer, matching: field),
      draft,
    );
    await tester.pump();
    await tester.tap(find.descendant(of: composer, matching: send));
    expect(sent.whereType<rs.SendIntent>().single.model, "kimi-k3.1-pro");
  }, variant: desktop);

  testWidgets("keeps a queued re-lock in force under a later restriction", (
    tester,
  ) async {
    final app = await account(tester, "privacy_stacked");
    final store = app.store;
    await openWeekend(tester, store);
    await showChat(tester, store, const Size(360, 780));
    await tester.enterText(field, draft);
    await tester.pump();
    expect(canSend(tester), isTrue);

    Future<void> showPrivacy() async {
      unawaited(
        openSettings(
          tester.element(field),
          store,
          onChat: store.openChat,
          privacy: true,
        ),
      );
      await tester.pumpAndSettle();
    }

    await showPrivacy();
    final restore = find.text("Restore switch confirmations");
    final saving = find.text("Saving…");
    expect(tester.widget<SwitchListTile>(lock).value, isFalse);
    final seen = store.privacyControls!.seen;
    await press(tester, lock);
    await drawUntil(
      tester,
      () => saving.evaluate().isNotEmpty,
      within: lateReply,
      what: "the pending re-lock",
    );
    await press(tester, restore);
    await drawUntil(
      tester,
      () =>
          store.privacyControls?.lastEdit ==
          const rs.PrivacyEditView(
            change: rs.WarnOnSwitchPrivacyChangeView(value: true),
            outcome: rs.PrivacyEditOutcome.pending,
          ),
      within: lateReply,
      what: "the second queued restriction",
    );
    await tester.pump();
    expect(store.privacyControls!.seen, seen);
    expect(tester.widget<SwitchListTile>(lock).value, isTrue);
    expect(saving, findsOne);
    expect(restore, findsNothing);
    Navigator.of(tester.element(lock)).pop();
    await tester.pumpAndSettle();
    await tester.tap(find.text("Back to chats"));
    await tester.pumpAndSettle();

    expect(store.privacyControls!.seen, seen);
    expect(choicePicker, findsOne);
    await heldDraft(tester, app);
    await showPrivacy();
    await drawUntil(
      tester,
      () {
        final prefs = store.privacyControls!;
        return prefs.lastEdit?.outcome == rs.PrivacyEditOutcome.done &&
            prefs.teeOnly &&
            prefs.warnOnSwitch &&
            saving.evaluate().isEmpty;
      },
      within: lateReply,
      what: "both confirmed restrictions and no Saving status",
    );
    expect(tester.widget<SwitchListTile>(lock).value, isTrue);
  }, variant: desktop);

  testWidgets("the draft waits for the logged TEE choice and a new press", (
    tester,
  ) async {
    final (:store, :sent) = await weekend(tester, const Size(360, 780));
    final chat = store.chat.value!;
    await tester.tap(choicePicker);
    await tester.pumpAndSettle();
    final bay = find.widgetWithText(MenuItemButton, "Bay Pro");
    expect(tester.widget<MenuItemButton>(bay).onPressed, isNull);
    await tester.tap(find.widgetWithText(MenuItemButton, "GLM 5.3"));
    await tester.pump();
    expect(canSend(tester), isFalse);
    await drawUntil(
      tester,
      () => store.chat.value?.recordedModel == "glm-5.3" && canSend(tester),
      what: "the confirmed TEE choice and enabled Send",
      within: lateReply,
    );
    final option = chat.modelChoices.singleWhere((o) => o.model == "glm-5.3");
    expect(sent.whereType<rs.ChooseModelIntent>(), [
      rs.ChooseModelIntent(
        chat: chat.id,
        model: "glm-5.3",
        seen: option.seen!,
        warning: rs.ModelChoiceWarning.none,
      ),
    ]);
    expect(store.chat.value!.level, rs.PrivacyLevelView.zdr);
    expect(prompt, findsNothing);
    expect(settingsLink, findsNothing);
    expect(sent.whereType<rs.SendIntent>(), isEmpty);
    expect(find.text(draft), findsOne);
    await tester.tap(send);
    final message = sent.whereType<rs.SendIntent>().single;
    expect(message.chat, chat.id);
    expect(message.text, draft);
  }, variant: desktop);

  for (final size in [const Size(360, 780), const Size(1280, 800)]) {
    testWidgets("the link opens the switch and keeps the draft at $size", (
      tester,
    ) async {
      final app = await weekend(tester, size);
      await tester.tap(settingsLink);
      await tester.pumpAndSettle();
      expect(lock.hitTestable(), findsOne);
      expect(tester.widget<SwitchListTile>(lock).value, isTrue);
      expect(app.sent.whereType<rs.SetPrivacyIntent>(), isEmpty);
      await edit(tester, app, unlock, () => press(tester, lock));
      Navigator.of(tester.element(lock)).pop();
      await tester.pumpAndSettle();
      await tester.tap(find.text("Back to chats"));
      await tester.pumpAndSettle();
      expect(settingsLink, findsNothing);
      expect(find.text(draft), findsOne);
      expect(canSend(tester), isTrue);
      expect(app.sent.whereType<rs.SendIntent>(), isEmpty);
      await tester.showKeyboard(field);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(app.sent.whereType<rs.SendIntent>().single.text, draft);
    }, variant: desktop);
  }

  testWidgets("the laptop route holds without prompting a model change", (
    tester,
  ) async {
    final app = await account(tester);
    final store = app.store;
    final laptop = store.homes.value.firstWhere(
      (home) => home.kind == rs.HomeKind.machine,
    );
    store.dispatch(rs.SelectHomeIntent(home: laptop.id));
    await drawUntil(
      tester,
      () => store.selectedHome?.id == laptop.id,
      what: "the selected laptop",
    );
    await showChat(tester, store, const Size(1280, 800));
    expect(
      find.text(
        "${laptop.name} sends messages outside a TEE. Start a new chat on a home that uses a TEE.",
      ),
      findsOne,
    );
    expect(prompt, findsNothing);
    expect(settingsLink, findsOne);
    await heldDraft(tester, app);
  }, variant: desktop);

  for (final fixed in [true, false]) {
    testWidgets("an unlocked chat uses its own default, fixed=$fixed", (
      tester,
    ) async {
      final app = await account(tester);
      final (:store, :sent) = app;
      for (final change in [unlock, if (fixed) bay]) {
        await edit(tester, app, change, () async {
          store.setPrivacy(store.privacyControls!, change);
        });
      }
      await showNewChat(tester, store);
      if (!fixed) {
        await edit(
          tester,
          app,
          const rs.UnlockedModelPrivacyChangeView(
            value: rs.LastUsedModelChoiceView(model: "bay"),
          ),
          () async {
            await tester.tap(picker);
            await tester.pumpAndSettle();
            await tester.tap(find.widgetWithText(MenuItemButton, "Bay Pro"));
            await tester.pump();
          },
        );
      }
      expect(find.byTooltip("Model: Bay Pro"), findsOne);
      await tester.enterText(field, draft);
      await tester.pump();
      await tester.tap(send);
      expect(sent.whereType<rs.SendIntent>().single.model, "bay");
      expect(sent.whereType<rs.SetSettingsIntent>(), isEmpty);
      expect(sent.whereType<rs.SetPrivacyIntent>(), hasLength(2));
    });
  }

  testWidgets("a suggestion rechecks the route before taking the pick", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.store.newChatModel.value = "gone";
    await pumpNewChat(tester, t);
    final button = find.widgetWithText(OutlinedButton, suggestions.first);
    final act = tester.widget<OutlinedButton>(button).onPressed!;
    void route(rs.PrivacyLevelView? level) {
      final cloud = homeAt(rs.HomeKind.cloud, level, enforces: true);
      t.apply(rs.HomesUpdate(homes: [cloud]));
    }

    route(null);
    act();
    await tester.pump();
    expect(tester.widget<OutlinedButton>(button).onPressed, isNull);
    expect(
      find.text("Waiting for Cloud to report how it connects to models."),
      findsOne,
    );
    expect(settingsLink, findsNothing);
    route(rs.PrivacyLevelView.tee);
    await tester.pump();
    expect(find.text("We can’t tell if this model runs in a TEE."), findsOne);
    expect(prompt, findsOne);
    expect(tester.widget<OutlinedButton>(button).onPressed, isNull);
    expect(t.store.newChatModel.value, "gone");
    expect(t.dispatched.whereType<rs.SendIntent>(), isEmpty);
  });

  testWidgets("a mixed account holds an open edit without a Settings link", (
    tester,
  ) async {
    final t = await editing.pumpEdit(tester);
    await tester.enterText(editing.field, draft);
    final cloud = homeAt(
      rs.HomeKind.cloud,
      rs.PrivacyLevelView.zdr,
      enforces: true,
    );
    t.apply(rs.HomesUpdate(homes: [cloud, homes.last]));
    await tester.pump();
    expect(settingsLink, findsNothing);
    expect(editing.canSend(tester), isFalse);
    await tester.tap(editing.send);
    expect(editing.edits(t), isEmpty);
    t.apply(const rs.HomesUpdate(homes: homes));
    await tester.pump();
    expect(editing.text(tester), draft);
    expect(editing.canSend(tester), isTrue);
  });
}
