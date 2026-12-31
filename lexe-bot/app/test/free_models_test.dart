// A plan lapse changes which model runs. The saved preference survives,
// and the user can still pick Free explicitly for one chat.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatView,
        FreeView,
        HomeKind,
        HomesUpdate,
        ModelView,
        PrivacyLevelView,
        RunView,
        SendFromOpeningIntent,
        SendIntent,
        SetModelIntent,
        SetSettingsIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/widget/models.dart' show ModelPicker;

import 'composer_test.dart'
    show models, pickModel, price, pumpComposer, settingsNaming;
import 'credit_views.dart' show activePlan, creditsView;
import 'fixtures.dart' show TestStore, homeAt;
import 'model_setting_test.dart' show menu, pumpSettings, showing;
import 'welcome_test.dart' show drawn, opening, openingIn, pumpNewChat;

final paid = creditsView(null, plan: activePlan(1795046400));
final free = creditsView(
  null,
  free: const FreeView(
    line: "Free",
    offersPlan: false,
    routines: "",
    routineWait: "",
  ),
);

final flash = models.first;
final glm = models.last;
final direct = ModelView(
  id: glm.id,
  name: glm.name,
  default_: true,
  seesImages: false,
  level: PrivacyLevelView.zdr,
);

ModelView locked({bool priced = true}) => ModelView(
  id: glm.id,
  name: glm.name,
  default_: false,
  price: priced ? price : null,
  relativeCost: priced ? 3.5 : null,
  withPlan: "With a plan",
  seesImages: false,
  level: PrivacyLevelView.tee,
);

Future<void> openModels(WidgetTester tester) async {
  await tester.tap(find.byType(ModelPicker));
  await tester.pumpAndSettle();
}

Finder row(ModelView model) => find.widgetWithText(MenuItemButton, model.name);

MenuItemButton item(WidgetTester tester, ModelView model) =>
    tester.widget<MenuItemButton>(row(model));

void main() {
  for (final priced in [true, false]) {
    testWidgets("a paid draft switches to Free for a task only on request "
        "(plan model priced: $priced)", (tester) async {
      final t = TestStore()
        ..signIn()
        ..apply(HomesUpdate(homes: openingIn()));
      final store = t.store;
      store.settings.value = settingsNaming(glm.id);
      store.models.value = models;
      await pumpNewChat(tester, t);
      await pickModel(tester, glm.name);

      final available = ModelView(
        id: flash.id,
        name: flash.name,
        default_: true,
        price: priced ? null : price,
        seesImages: true,
        level: PrivacyLevelView.tee,
      );
      store.credits.value = free;
      store.models.value = [locked(priced: priced), available];
      await tester.pump();
      expect(store.newChatModel.value, glm.id);
      expect(find.byTooltip("Model: ${glm.name}"), findsOne);
      await openModels(tester);
      expect(find.text("With a plan"), findsOne);
      expect(find.text("3.5x the price"), findsNothing);
      final stale = item(tester, glm);
      expect(stale.enabled, isFalse);
      expect((stale.leadingIcon! as Visibility).visible, isFalse);
      expect(find.textContaining("for this chat only"), findsOne);
      expect(item(tester, flash).enabled, isTrue);

      await tester.tap(row(flash));
      await tester.pumpAndSettle();
      expect(store.newChatModel.value, flash.id);
      expect(t.dispatched.whereType<SendFromOpeningIntent>(), isEmpty);
      await tester.tap(find.text(opening.tasks.first));
      expect(t.dispatched.whereType<SendFromOpeningIntent>(), [
        SendFromOpeningIntent(
          opening: drawn,
          text: opening.tasks.first,
          model: flash.id,
          namesEffort: true,
        ),
      ]);
      expect(store.newChatModel.value, isNull);
      expect(t.dispatched.whereType<SetSettingsIntent>(), isEmpty);
    });
  }

  testWidgets("a sole unmarked model goes with a draft only if reselected", (
    tester,
  ) async {
    final t = await pumpComposer(tester, chat: null);
    final store = t.store;
    store.settings.value = settingsNaming(glm.id);
    store.models.value = [flash];
    store.credits.value = free;
    await tester.pump();
    expect(find.byTooltip("Model: ${flash.name}"), findsOne);
    expect(store.newChatModel.value, isNull);

    Future<void> send(String text) async {
      await tester.enterText(find.byType(TextField), text);
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
    }

    await send("Default");
    await pickModel(tester, flash.name);
    expect(store.newChatModel.value, flash.id);
    await send("Explicit");
    expect(t.dispatched.whereType<SendIntent>(), [
      const SendIntent(text: "Default", namesEffort: true),
      SendIntent(text: "Explicit", model: flash.id, namesEffort: true),
    ]);
    expect(t.dispatched.whereType<SetSettingsIntent>(), isEmpty);
  });

  testWidgets("reselecting Free sets only the open chat, without resending", (
    tester,
  ) async {
    final t = await pumpComposer(tester);
    final store = t.store;
    store.models.value = [flash, locked()];
    store.newChatModel.value = glm.id;
    store.chat.value = ChatView(
      id: "a",
      home: "cloud",
      title: "Notes",
      model: flash.id,
      run: RunView.idle,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    await tester.pump();
    await pickModel(tester, flash.name);
    expect(t.dispatched, [SetModelIntent(chat: "a", model: flash.id)]);
    expect(store.newChatModel.value, glm.id);
  });

  testWidgets("a credit update alone can lock an open menu", (tester) async {
    final t = await pumpComposer(tester, chat: null);
    final store = t.store;
    store.models.value = models;
    store.settings.value = settingsNaming(glm.id);
    await tester.pump();
    await openModels(tester);
    final pick = item(tester, flash).onPressed!;

    // Older catalogs leave both rows unmarked. Even a pending tap fails.
    store.credits.value = free;
    pick();
    await tester.pumpAndSettle();
    expect(item(tester, glm).enabled, isFalse);
    expect(item(tester, flash).enabled, isFalse);
    expect(find.textContaining("for this chat only"), findsNothing);
    expect(store.newChatModel.value, isNull);
    expect(t.dispatched, isEmpty);
  });

  testWidgets("a pending Free pick cannot change a restored plan", (
    tester,
  ) async {
    final t = await pumpComposer(tester, chat: null);
    final store = t.store;
    store.models.value = [flash, locked()];
    store.settings.value = settingsNaming(glm.id);
    await tester.pump();
    await openModels(tester);
    final pick = item(tester, flash).onPressed!;
    store.credits.value = free;
    // The other unmarked model counts even though it has no price and
    // doesn't run in secure hardware.
    store.models.value = [flash, direct];
    pick();
    expect(store.newChatModel.value, isNull);
    store.credits.value = paid;
    pick();
    expect(store.newChatModel.value, isNull);
    expect(t.dispatched, isEmpty);
  });

  testWidgets("a plan restores a personal route to a non-TEE model", (
    tester,
  ) async {
    final t = await pumpComposer(tester, chat: null);
    final store = t.store;
    store.settings.value = settingsNaming(null);
    store.homes.value = [
      homeAt(HomeKind.machine, PrivacyLevelView.unchecked, selected: true),
    ];
    store.models.value = [direct];
    store.credits.value = free;
    await tester.pump();
    await openModels(tester);
    expect(item(tester, glm).enabled, isFalse);
    store.credits.value = paid;
    await tester.pumpAndSettle();
    await tester.tap(row(glm));
    await tester.pumpAndSettle();
    expect(store.newChatModel.value, glm.id);
    final saved = t.dispatched.whereType<SetSettingsIntent>().single;
    expect(saved.model, glm.id);
    expect(saved.modelFixed, isFalse);
  });

  testWidgets("Settings shows the effective model before plan labels arrive", (
    tester,
  ) async {
    final t = await pumpSettings(
      tester,
      model: glm.id,
      effective: flash.id,
      models: models,
    );
    t.store.credits.value = free;
    await tester.pumpAndSettle();
    expect(showing(flash.name), findsOne);
    expect(t.store.settings.value!.model, glm.id);
  });

  testWidgets("Settings keeps the paid preference through a lapse", (
    tester,
  ) async {
    final t = await pumpSettings(tester, model: glm.id, models: models);
    await tester.ensureVisible(menu);
    await tester.pumpAndSettle();
    expect(showing(glm.name), findsOne);
    await tester.tap(menu);
    await tester.pumpAndSettle();

    final store = t.store;
    store.models.value = [flash, locked()];
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining(RegExp(r'^Last used\b')).last);
    await tester.pumpAndSettle();
    expect(showing(flash.name), findsOne);
    expect(t.dispatched.whereType<SetSettingsIntent>(), isEmpty);

    for (final single in [false, true]) {
      if (single) {
        store.models.value = [flash];
        store.credits.value = free;
        await tester.pumpAndSettle();
      }
      final field = tester.widget<DropdownButton<String>>(menu);
      final items = field.items!;
      // The caption comes first, then Last used and the models.
      final rows = items.skip(1).take(1 + store.models.value.length);
      expect((rows.first.child as Text).data, startsWith("Last used"));
      expect(
        rows.skip(1).map((r) => r.value),
        store.models.value.map((m) => m.id),
      );
      for (final row in rows) {
        expect(row.enabled, isFalse);
        field.onChanged!(row.value);
      }
      expect(t.dispatched.whereType<SetSettingsIntent>(), isEmpty);
    }

    store.credits.value = paid;
    store.models.value = models;
    await tester.pumpAndSettle();
    expect(showing(glm.name), findsOne);
  });
}
