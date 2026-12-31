// Settings' model for new chats, at a small phone's width: its layout, and
// the default model shown for a fixed setting with no model or one the
// server no longer lists. On the fake: "Last used", the choice until a model
// is chosen there, and whether a new chat's pick is written as the setting.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        Intent,
        ModelView,
        ModelsUpdate,
        Pays,
        PrivacyLevelView,
        SetSettingsIntent,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/transfers.dart' show ClientFileCalls;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/models.dart' show ModelPicker;

import 'fake.dart' show until, waitForSettings;
import 'fixtures.dart';

/// The settings page at 360 wide, its model for new chats `model`, fixed,
/// and `models` offered, over the store it gives.
Future<TestStore> pumpSettings(
  WidgetTester tester, {
  String? model,
  String? effective,
  required List<ModelView> models,
}) async {
  tester.view.physicalSize =
      const Size(360, 780) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(
    SettingsUpdate(
      settings: SettingsView(
        model: model,
        modelFixed: true,
        newChatModel: effective,
        mode: ApprovalMode.ask,
        send: sendAsk,
        memory: true,
        about: aboutNothing,
        deposit: const CheckingDepositView(),
        earlierDeposits: const [],
        verification: unverified,
        version: "lexe.bot 0.1.2",
      ),
    ),
  );
  t.apply(ModelsUpdate(models: models));
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: t.store, onChat: (_) {}),
      ),
    ),
  );
  await tester.scrollUntilVisible(
    find.text(title),
    200,
    scrollable: find.byType(Scrollable).first,
  );
  return t;
}

const title = "Model for new chats";

/// A store over the fake, signed in, once its settings and models are read,
/// and each intent sent through it, tall enough to build all of Settings.
Future<({ClientStore store, List<Intent> sent})> startOnFake(
  WidgetTester tester, {
  String scenario = "signed_in",
}) async {
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  // The fake starts outside the test's fake clock, which would hold its
  // replies.
  final store = await tester.runAsync(() async {
    final client = AppClient.fake(scenario: scenario, pays: Pays.here);
    final store = ClientStore(
      dispatch: (intent) {
        sent.add(intent);
        client.dispatch(intent: intent);
      },
      nextUpdates: client.nextUpdates,
      fileCalls: ClientFileCalls(client),
      onClose: () {
        client.close();
        client.dispose();
      },
    );
    addTearDown(store.close);
    await until(
      () => store.models.value.isNotEmpty && store.settings.value != null,
    );
    return store;
  });
  return (store: store!, sent: sent);
}

/// Settings over `store`.
Future<void> showSettings(WidgetTester tester, ClientStore store) async {
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: store, onChat: (_) {}),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// A new chat's composer over `store`.
Future<void> showNewChat(WidgetTester tester, ClientStore store) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: Composer(store: store, chat: null, run: null)),
    ),
  );
  await tester.pump();
}

final menu = find.byType(DropdownButton<String>);

/// The closed menu's name of its choice, `name`. The menu holds each row's
/// name, and shows the chosen one's alone.
Finder showing(String name) => find.descendant(
  of: find.descendant(
    of: menu,
    matching: find.byWidgetPredicate(
      (widget) => widget is Visibility && widget.visible,
    ),
  ),
  matching: find.text(name),
);

/// Chooses `name` in Settings' menu.
Future<void> choose(WidgetTester tester, String name) async {
  await tester.tap(menu);
  await tester.pumpAndSettle();
  // The open menu's, over the closed one's.
  await tester.tap(find.text(name).last);
  await tester.pumpAndSettle();
}

/// Picks `name` in a new chat's model picker.
Future<void> pickForNewChat(WidgetTester tester, String name) async {
  await tester.tap(find.byType(ModelPicker));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
  await tester.tap(
    find.descendant(of: find.byType(MenuItemButton), matching: find.text(name)),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
}

/// The settings `settings` with `model` and `modelFixed`, as written.
SetSettingsIntent written(
  SettingsView settings, {
  required String? model,
  required bool modelFixed,
}) => SetSettingsIntent(
  model: model,
  modelFixed: modelFixed,
  mode: settings.mode,
  send: settings.send.mode,
  memory: settings.memory,
);

void main() {
  testWidgets("at 360 wide, the title takes one line, the menu under it, in "
      "line with it, which a screen reader calls by the title", (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpSettings(
      tester,
      models: const [
        ModelView(
          id: "deepseek-v4.1-flash",
          name: "DeepSeek V4.1 Flash (1017)",
          default_: true,
          relativeCost: null,
          seesImages: false,
          level: PrivacyLevelView.tee,
        ),
      ],
    );
    expect(tester.takeException(), isNull);

    // One line: its text's boxes all start at one height.
    final label = find.text(title);
    final paragraph = tester.renderObject<RenderParagraph>(label);
    final boxes = paragraph.getBoxesForSelection(
      const TextSelection(baseOffset: 0, extentOffset: title.length),
    );
    expect({for (final box in boxes) box.top}, hasLength(1));

    final shown = find.text("DeepSeek V4.1 Flash (1017)");
    expect(
      tester.getTopLeft(shown).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(label).dy),
    );
    expect(tester.getTopLeft(shown).dx, tester.getTopLeft(label).dx);
    expect(
      tester.getSemantics(menu),
      isSemantics(
        label: "$title\nDeepSeek V4.1 Flash (1017)",
        isButton: true,
        hasTapAction: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets("a fixed setting with no model shows the default, and a model "
      "chosen there is written fixed", (tester) async {
    final t = await pumpSettings(
      tester,
      models: const [
        ModelView(
          id: "deepseek-v4-1-flash-1214",
          name: "DeepSeek V4.1 Flash 1214",
          default_: true,
          relativeCost: null,
          seesImages: true,
          level: PrivacyLevelView.tee,
        ),
        ModelView(
          id: "glm-5-3",
          name: "GLM 5.3",
          default_: false,
          relativeCost: null,
          seesImages: false,
          level: PrivacyLevelView.tee,
        ),
      ],
    );
    final before = t.store.settings.value!;
    expect(tester.takeException(), isNull);
    expect(showing("DeepSeek V4.1 Flash 1214"), findsOne);

    await tester.ensureVisible(menu);
    await tester.pumpAndSettle();
    await choose(tester, "GLM 5.3");
    expect(t.dispatched.whereType<SetSettingsIntent>(), [
      written(before, model: "glm-5-3", modelFixed: true),
    ]);
  });

  testWidgets("a model the server no longer lists reads as the default", (
    tester,
  ) async {
    await pumpSettings(
      tester,
      model: "deepseek-v4-1-flash",
      models: const [
        ModelView(
          id: "deepseek-v4-1-flash-1214",
          name: "DeepSeek V4.1 Flash 1214",
          default_: true,
          relativeCost: null,
          seesImages: true,
          level: PrivacyLevelView.tee,
        ),
        ModelView(
          id: "glm-5-3",
          name: "GLM 5.3",
          default_: false,
          relativeCost: null,
          seesImages: false,
          level: PrivacyLevelView.tee,
        ),
      ],
    );
    expect(tester.takeException(), isNull);
    expect(showing("DeepSeek V4.1 Flash 1214"), findsOne);
  });

  group("on the fake", () {
    testWidgets("is Last used at first, the first choice, above the models", (
      tester,
    ) async {
      final (:store, sent: _) = await startOnFake(tester);
      await showSettings(tester, store);
      expect(showing("Last used"), findsOne);

      await tester.tap(menu);
      await tester.pumpAndSettle();
      final lastUsed = tester.getRect(find.text("Last used").last);
      final first = tester.getRect(find.text("DeepSeek V4.1 Flash 1214").last);
      expect(lastUsed.bottom, lessThanOrEqualTo(first.top));
      expect(lastUsed.left, first.left);
      // No row for the default apart from its model's.
      expect(find.textContaining(RegExp(r"^Default \(")), findsNothing);
    });

    testWidgets("is fixed by a model chosen there, which a new chat's pick "
        "then leaves", (tester) async {
      final (:store, :sent) = await startOnFake(tester);
      final before = store.settings.value!;
      await showSettings(tester, store);
      await choose(tester, "GLM 5.3");
      expect(sent.whereType<SetSettingsIntent>(), [
        written(before, model: "glm-5.3", modelFixed: true),
      ]);
      await waitForSettings(tester, store, (settings) => settings.modelFixed);
      expect(showing("GLM 5.3"), findsOne);

      await showNewChat(tester, store);
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);
      await pickForNewChat(tester, "Kimi K3.1 Pro");
      expect(find.byTooltip("Model: Kimi K3.1 Pro"), findsOne);
      expect(sent.whereType<SetSettingsIntent>(), hasLength(1));
      expect(store.settings.value!.model, "glm-5.3");
    });

    testWidgets("follows a new chat's pick again once Last used is chosen", (
      tester,
    ) async {
      final (:store, :sent) = await startOnFake(tester);
      final before = store.settings.value!;
      await showSettings(tester, store);
      await choose(tester, "GLM 5.3");
      await waitForSettings(tester, store, (settings) => settings.modelFixed);
      await choose(tester, "Last used");
      expect(
        sent.whereType<SetSettingsIntent>().last,
        written(before, model: "glm-5.3", modelFixed: false),
      );
      await waitForSettings(tester, store, (settings) => !settings.modelFixed);
      expect(showing("Last used"), findsOne);

      await showNewChat(tester, store);
      await pickForNewChat(tester, "Kimi K3.1 Pro");
      expect(
        sent.whereType<SetSettingsIntent>().last,
        written(before, model: "kimi-k3.1-pro", modelFixed: false),
      );
      await waitForSettings(
        tester,
        store,
        (settings) => settings.model == "kimi-k3.1-pro",
      );

      await showSettings(tester, store);
      expect(showing("Last used"), findsOne);

      // The next new chat, after this one's first message, starts on it.
      await showNewChat(tester, store);
      await tester.enterText(find.byType(TextField), "Hello");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
      expect(store.newChatModel.value, isNull);
      expect(find.byTooltip("Model: Kimi K3.1 Pro"), findsOne);
    });
  });
}
