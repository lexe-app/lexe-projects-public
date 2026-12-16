// A model's cost against the cheapest, and its price, as the pickers show
// them: the composer's, and Settings' model for new chats.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        ModelView,
        ModelsUpdate,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/models.dart'
    show costCaption, costMultiplier, costSpoken, priceCaption;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/models.dart' show ModelChoice, ModelPicker;

import 'fixtures.dart';

/// The fake's models: two with a cost, and one without.
const models = [
  ModelView(
    id: "deepseek-v4.1-flash",
    name: "DeepSeek V4.1 Flash",
    default_: true,
    relativeCost: 1,
    seesImages: true,
  ),
  ModelView(
    id: "glm-5.3",
    name: "GLM 5.3",
    default_: false,
    relativeCost: 3.5,
    seesImages: false,
  ),
  ModelView(
    id: "qwen3.5-coder",
    name: "Qwen 3.5 Coder",
    default_: false,
    relativeCost: null,
    seesImages: false,
  ),
];

/// Opens the composer's picker of `models`.
Future<void> openPicker(WidgetTester tester, List<ModelView> models) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ModelPicker(
          model: models.first.id,
          name: models.first.name,
          models: models,
          onSelected: (_) {},
        ),
      ),
    ),
  );
  await tester.tap(find.byType(ModelPicker));
  await tester.pumpAndSettle();
}

void main() {
  test("a cost is a multiplier to one decimal, whole from 10 up", () {
    expect(costMultiplier(1), "1x");
    expect(costMultiplier(3.449), "3.4x");
    // Dart rounds a half away from zero.
    expect(costMultiplier(3.45), "3.5x");
    expect(costMultiplier(9.96), "10x");
    expect(costMultiplier(12.4), "12x");
  });

  test("a row shown at 1x is said as the cheapest model's cost", () {
    expect(costSpoken("GLM 5.3", 1), "GLM 5.3, the cheapest model's cost");
    expect(costSpoken("GLM 5.3", 1.04), "GLM 5.3, the cheapest model's cost");
    expect(
      costSpoken("GLM 5.3", 1.05),
      "GLM 5.3, 1.1 times the cheapest model's cost",
    );
  });

  testWidgets("the chat's picker shows each cost under one caption", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await openPicker(tester, models);

    expect(find.text(costCaption), findsOneWidget);
    expect(find.text("1x"), findsOneWidget);
    expect(find.text("3.5x"), findsOneWidget);
    // A screen reader hears the cost with the name, in words.
    expect(
      find.bySemanticsLabel("GLM 5.3, 3.5 times the cheapest model's cost"),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel("DeepSeek V4.1 Flash, the cheapest model's cost"),
      findsOneWidget,
    );
    // A model without a cost shows its name alone.
    expect(find.bySemanticsLabel("Qwen 3.5 Coder"), findsOneWidget);
    semantics.dispose();
  });

  testWidgets("the chat's picker shows each price under its cost", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const flash = "900 in · 15 cached · 2,175 out";
    final priced = [
      for (final model in models)
        ModelView(
          id: model.id,
          name: model.name,
          default_: model.default_,
          relativeCost: model.relativeCost,
          price: model.relativeCost == 1 ? flash : null,
          seesImages: model.seesImages,
        ),
    ];
    await openPicker(tester, priced);

    expect(find.text(costCaption), findsOneWidget);
    expect(find.text(priceCaption), findsOneWidget);
    // Under the row's name and cost; the picker's button shows the name too.
    final name = tester.getCenter(
      find.descendant(
        of: find.byType(ModelChoice),
        matching: find.text("DeepSeek V4.1 Flash"),
      ),
    );
    final price = tester.getCenter(find.text(flash));
    expect(price.dy, greaterThan(name.dy));
    expect(
      find.bySemanticsLabel(
        "DeepSeek V4.1 Flash, the cheapest model's cost, "
        "$flash, in credits per million tokens",
      ),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel("GLM 5.3, 3.5 times the cheapest model's cost"),
      findsOneWidget,
    );
    semantics.dispose();
  });

  testWidgets("with no model's cost, the picker has no caption", (
    tester,
  ) async {
    final costless = [
      for (final model in models)
        ModelView(
          id: model.id,
          name: model.name,
          default_: model.default_,
          relativeCost: null,
          seesImages: false,
        ),
    ];
    await openPicker(tester, costless);

    expect(find.text("GLM 5.3"), findsOneWidget);
    expect(find.text(costCaption), findsNothing);
    expect(find.textContaining(RegExp(r"\dx$")), findsNothing);
  });

  testWidgets("Settings' menu shows costs at 360 wide, the chosen name alone", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view.physicalSize =
        const Size(360, 780) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.apply(
      const SettingsUpdate(
        settings: SettingsView(
          mode: ApprovalMode.ask,
          send: sendAsk,
          memory: true,
          about: aboutNothing,
          deposit: CheckingDepositView(),
          earlierDeposits: [],
          verification: unverified,
        ),
      ),
    );
    t.apply(const ModelsUpdate(models: models));
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: t.store, onChat: (_) {}),
        ),
      ),
    );
    const chosen = "Default (DeepSeek V4.1 Flash)";
    // At the top, so the open menu has room for its caption above it.
    await tester.ensureVisible(find.text(chosen));
    await tester.pumpAndSettle();
    expect(find.text("1x"), findsNothing);

    await tester.tap(find.text(chosen));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text(costCaption), findsOneWidget);
    // The default's row and its model's, each with its cost on its line.
    expect(find.text("1x"), findsNWidgets(2));
    final row = find.text(chosen).last;
    final cost = find.text("1x").first;
    expect(tester.getCenter(cost).dy, tester.getCenter(row).dy);
    expect(find.text("3.5x"), findsOneWidget);
    expect(
      find.bySemanticsLabel("$chosen, the cheapest model's cost"),
      findsOneWidget,
    );
    semantics.dispose();
  });
}
