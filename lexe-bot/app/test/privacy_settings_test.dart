import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/store.dart' show ClientStore;

import 'fake.dart' show drawUntil, waitForSettings;
import 'model_setting_test.dart'
    show menu, showNewChat, showSettings, showing, startOnFake, title, written;
import 'settings_fixture.dart' show openSettingsForTest;

final lock = find.widgetWithText(SwitchListTile, "TEE models only");
final memory = find.widgetWithText(
  SwitchListTile,
  "Memory access outside a TEE",
);
const unlock = rs.TeeOnlyPrivacyChangeView(value: false);
const bay = rs.UnlockedModelPrivacyChangeView(
  value: rs.FixedModelChoiceView(model: "bay"),
);
const lateReply = Duration(seconds: 30);

void noRetentionClaims() => expect(
  find.textContaining(
    RegExp(r'\bZDR\b|zero data retention|non-TEE', caseSensitive: false),
    findRichText: true,
  ),
  findsNothing,
);

typedef Account = ({ClientStore store, List<rs.Intent> sent});

Future<Account> account(
  WidgetTester tester, [
  String scenario = "privacy_lock",
]) async {
  final app = await startOnFake(tester, scenario: scenario);
  final store = app.store;
  await drawUntil(
    tester,
    () =>
        store.settings.value?.privacy != null &&
        store.readCredit != null &&
        store.homes.value.isNotEmpty &&
        (scenario == "signed_in" ||
            (store.homes.value.length == 2 && store.privacyControls != null)),
    within: lateReply,
    what: "privacy and the homes' reports",
  );
  return app;
}

Future<void> edit(
  WidgetTester tester,
  Account app,
  rs.PrivacyChangeView change,
  Future<void> Function() act,
) async {
  rs.PrivacyView prefs() => app.store.settings.value!.privacy!;
  final seen = prefs().seen;
  final before = app.sent.length;
  await act();
  expect(app.sent.skip(before).whereType<rs.SetPrivacyIntent>(), [
    rs.SetPrivacyIntent(seen: seen, change: change),
  ]);
  await drawUntil(
    tester,
    () =>
        prefs().seen != seen &&
        prefs().lastEdit?.outcome == rs.PrivacyEditOutcome.done,
    within: lateReply,
    what: "confirmation of $change",
  );
}

Future<void> press(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pump();
  await tester.tap(target);
  await tester.pump();
}

Future<void> choose(WidgetTester tester, Finder field, String name) async {
  await press(tester, field);
  await tester.pumpAndSettle();
  final option = find.text(name).last;
  await press(tester, option);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets("a saved unlocked model stays dormant without enforcement", (
    tester,
  ) async {
    final app = await account(tester, "signed_in");
    final (:store, :sent) = app;
    for (final change in [
      unlock,
      const rs.UnlockedModelPrivacyChangeView(
        value: rs.FixedModelChoiceView(model: "glm-5.3"),
      ),
    ]) {
      await edit(tester, app, change, () async {
        store.setPrivacy(store.settings.value!.privacy!, change);
      });
    }
    await showSettings(tester, store);
    await tester.ensureVisible(find.text(title));
    expect(lock, findsNothing);
    expect(showing("Last used"), findsOne);

    await showNewChat(tester, store);
    await tester.enterText(find.byType(TextField), "Hello");
    await tester.pump();
    await tester.tap(find.byTooltip("Send"));
    expect(sent.whereType<rs.SendIntent>().single.model, isNull);
    expect(sent.whereType<rs.SetPrivacyIntent>(), hasLength(2));
    expect(sent.whereType<rs.SetSettingsIntent>(), isEmpty);
  });

  testWidgets(
    "privacy edits name the displayed revision and keep defaults separate",
    (tester) async {
      final app = await account(tester);
      final (:store, :sent) = app;
      tester.view.physicalSize =
          const Size(360, 780) * tester.view.devicePixelRatio;
      await openSettingsForTest(tester, store, setting: "Privacy");
      await tester.ensureVisible(lock);
      await tester.pump();
      expect(tester.widget<SwitchListTile>(lock).value, isTrue);
      expect(find.text(title), findsNothing);
      await tester.ensureVisible(memory);
      await tester.pump();
      expect(tester.widget<SwitchListTile>(memory).onChanged, isNull);
      expect(
        find.text(
          "Let models outside a TEE read and change memory. This requires "
          "memory on and TEE models only off. A chat can still quote earlier "
          "memories.",
        ),
        findsOne,
      );
      noRetentionClaims();
      await press(tester, menu.last);
      await tester.pumpAndSettle();
      expect(find.text("Outside a TEE"), findsOne);
      expect(
        find.text(
          "The model’s host can read the chat when it runs outside a TEE.",
        ),
        findsOne,
      );
      noRetentionClaims();
      Navigator.of(tester.element(find.text("Outside a TEE"))).pop();
      await tester.pumpAndSettle();
      final before = store.settings.value!;
      await choose(tester, menu.first, "GLM 5.3");
      expect(sent.whereType<rs.SetSettingsIntent>(), [
        written(before, model: "glm-5.3", modelFixed: true),
      ]);
      await waitForSettings(
        tester,
        store,
        (s) => s.privacy?.lockedModel == "glm-5.3",
      );
      await edit(tester, app, unlock, () => press(tester, lock));
      await edit(
        tester,
        app,
        const rs.NonTeeMemoryPrivacyChangeView(value: true),
        () => press(tester, memory),
      );
      await edit(tester, app, bay, () => choose(tester, menu.last, "Bay Pro"));

      const skip = rs.WarnOnSwitchPrivacyChangeView(value: false);
      await edit(tester, app, skip, () async {
        store.setPrivacy(store.privacyControls!, skip);
      });
      await edit(
        tester,
        app,
        const rs.WarnOnSwitchPrivacyChangeView(value: true),
        () => press(tester, find.text("Restore switch confirmations")),
      );
      expect(store.privacyControls!.lockedModel, "glm-5.3");
      expect(store.privacyControls!.unlockedModel, bay.value);
      expect(sent.whereType<rs.SetSettingsIntent>(), hasLength(1));
    },
  );

  testWidgets("shows the requested unlock and keeps memory grants disabled", (
    tester,
  ) async {
    final (:store, sent: _) = await account(tester, "privacy_race");
    await tester.pumpWidget(LexeBotApp(store: store));
    await drawUntil(tester, () => find.byType(Scaffold).evaluate().isNotEmpty);
    unawaited(
      openSettings(
        tester.element(find.byType(Scaffold).first),
        store,
        onChat: store.openChat,
        privacy: true,
      ),
    );
    await tester.pumpAndSettle();
    await press(tester, lock);
    await drawUntil(
      tester,
      () => find.text("Saving…").evaluate().isNotEmpty,
      within: lateReply,
      what: "the pending unlock",
    );
    expect(tester.widget<SwitchListTile>(lock).value, isFalse);
    expect(store.privacyControls!.teeOnly, isTrue);
    expect(tester.widget<SwitchListTile>(memory).onChanged, isNull);
    await drawUntil(
      tester,
      () => find
          .text("Another device changed this setting first.")
          .evaluate()
          .isNotEmpty,
      within: lateReply,
      what: "the competing edit",
    );
    expect(tester.widget<SwitchListTile>(lock).value, isTrue);
    expect(tester.widget<SwitchListTile>(memory).value, isFalse);
  });
}
