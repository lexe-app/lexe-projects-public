// The pickers of models, the composer's and Settings' model for new chats,
// with each model's price against the cheapest's, and the models' prices that
// they open.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        HomeKind,
        HomeView,
        ModelPriceView,
        ModelView,
        ModelsUpdate,
        PriceView,
        PrivacyLevelView,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/models.dart'
    show
        ModelOptions,
        costMultiplier,
        modelChoices,
        modelsCaption,
        relativePrice;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/level.dart' show LevelGlyph;
import 'package:lexe_bot/widget/models.dart'
    show ModelPicker, ModelPrices, pricesItem;

import 'fixtures.dart';

const flashPrice = ModelPriceView(
  reads: PriceView(perWords: "1.3", perTokens: "900"),
  recent: PriceView(perWords: "0.02", perTokens: "15"),
  writes: PriceView(perWords: "3.0", perTokens: "2,175"),
);

const glmPrice = ModelPriceView(
  reads: PriceView(perWords: "3.8", perTokens: "2,700"),
  recent: PriceView(perWords: "0.9", perTokens: "675"),
  writes: PriceView(perWords: "12.1", perTokens: "8,625"),
);

/// Two models with a price and a cost, and one without.
const models = [
  ModelView(
    id: "deepseek-v4.1-flash",
    name: "DeepSeek V4.1 Flash 1214",
    default_: true,
    relativeCost: 1,
    price: flashPrice,
    seesImages: true,
    level: PrivacyLevelView.tee,
  ),
  ModelView(
    id: "glm-5.3",
    name: "GLM 5.3",
    default_: false,
    relativeCost: 3.43,
    price: glmPrice,
    seesImages: false,
    level: PrivacyLevelView.tee,
  ),
  ModelView(
    id: "qwen3.5-coder",
    name: "Qwen 3.5 Coder",
    default_: false,
    relativeCost: null,
    seesImages: false,
    level: PrivacyLevelView.tee,
  ),
];

/// Sizes the window `width` wide, with text at `scale`.
void sizeWindow(WidgetTester tester, double width, {double scale = 1}) {
  tester.view.physicalSize = Size(width, 900) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

/// Shows the composer's picker of `models`, on `home` in a chat at
/// `chatLevel`, and with `open`, opens it.
Future<void> openPicker(
  WidgetTester tester,
  List<ModelView> models, {
  HomeView? home,
  PrivacyLevelView? chatLevel,
  bool open = true,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        // A new picker each time, its menu closed.
        body: ModelPicker(
          key: UniqueKey(),
          model: models.first.id,
          name: models.first.name,
          showRelativePrice: false,
          options: ModelOptions(models, null),
          home: home,
          chatLevel: chatLevel,
          onSelected: (_) {},
        ),
      ),
    ),
  );
  if (!open) return;
  await tester.tap(find.byType(ModelPicker));
  await tester.pumpAndSettle();
}

/// The open menu's model rows, each its name and lock: closed, open or none.
List<(String, String?)> lockedRows(WidgetTester tester) {
  String? lock(Finder row) {
    final glyph = find.descendant(of: row, matching: find.byType(LevelGlyph));
    if (glyph.evaluate().isEmpty) return null;
    final level = tester.widget<LevelGlyph>(glyph).level;
    return level == PrivacyLevelView.tee ? "closed" : "open";
  }

  return [
    for (final model in models)
      if (find.ancestor(
            of: find.text(model.name),
            matching: find.byType(MenuItemButton),
          )
          case final row when row.evaluate().isNotEmpty)
        (model.name, lock(row)),
  ];
}

/// [models] with GLM at ZDR.
final zdrGlm = [
  for (final model in models)
    model.id != "glm-5.3"
        ? model
        : ModelView(
            id: model.id,
            name: model.name,
            default_: model.default_,
            relativeCost: model.relativeCost,
            price: model.price,
            seesImages: model.seesImages,
            level: PrivacyLevelView.zdr,
          ),
];

/// Checks that `texts` show on one line, left to right, as a table's row.
/// Each is the first of its text, as a column's name is again its term's.
void expectRow(WidgetTester tester, List<String> texts) {
  final boxes = [
    for (final text in texts) tester.getRect(find.text(text).first),
  ];
  for (final (i, box) in boxes.indexed.skip(1)) {
    final before = boxes[i - 1];
    expect(box.top, moreOrLessEquals(before.top), reason: texts[i]);
    expect(box.left, greaterThanOrEqualTo(before.right), reason: texts[i]);
  }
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

  test("a row ends with its price against the cheapest's, or nothing", () {
    final [flash, glm, qwen] = models;
    expect(relativePrice(flash), "Cheapest");
    expect(relativePrice(glm), "3.4x the price");
    expect(relativePrice(qwen), null);
    // Shown as 1x, it is the cheapest's too.
    final near = ModelView(
      id: glm.id,
      name: glm.name,
      default_: false,
      relativeCost: 1.04,
      price: glmPrice,
      seesImages: false,
      level: PrivacyLevelView.tee,
    );
    expect(relativePrice(near), "Cheapest");
    // A price that no other compares with ends it with nothing.
    final alone = ModelView(
      id: glm.id,
      name: glm.name,
      default_: false,
      price: glmPrice,
      seesImages: false,
      level: PrivacyLevelView.tee,
    );
    expect(relativePrice(alone), null);
  });

  test("a model without a price isn't offered, unless it is the chosen one, "
      "or none has one", () {
    final [flash, glm, qwen] = models;
    expect(modelChoices(models, glm.id), [flash, glm]);
    expect(modelChoices(models, null), [flash, glm]);
    expect(modelChoices(models, qwen.id), models);
    expect(modelChoices([qwen], null), [qwen]);
  });

  testWidgets(
    "the chat's picker says why some models are missing, and links to prices",
    (tester) async {
      final semantics = tester.ensureSemantics();
      await openPicker(tester, models);

      expect(find.text(modelsCaption), findsOneWidget);
      expect(find.text("Cheapest"), findsNothing);
      expect(find.text("3.4x the price"), findsNothing);
      expect(find.text("Qwen 3.5 Coder"), findsNothing);
      // The caption, the models, then how prices work, between rules.
      final tops = [
        for (final text in [
          modelsCaption,
          "DeepSeek V4.1 Flash 1214",
          "GLM 5.3",
          pricesItem,
        ])
          tester.getTopLeft(find.text(text).last).dy,
      ];
      expect(tops, [...tops]..sort());
      expect(find.byType(Divider), findsNWidgets(2));
      // A screen reader hears each row's words as they show.
      expect(find.bySemanticsLabel(RegExp(r"^GLM 5\.3")), findsOneWidget);
      semantics.dispose();
    },
  );

  testWidgets("the chat's picker locks each model as its home sends it, and "
      "says no one else reads the chats only while every lock is closed", (
    tester,
  ) async {
    const flash = "DeepSeek V4.1 Flash 1214";
    const glm = "GLM 5.3";
    final checks = homeAt(HomeKind.cloud, PrivacyLevelView.tee);
    final direct = homeAt(HomeKind.machine, PrivacyLevelView.unchecked);
    final unknown = homeAt(HomeKind.machine, null);

    await openPicker(tester, models, home: checks);
    expect(lockedRows(tester), [(flash, "closed"), (glm, "closed")]);
    expect(find.text(modelsCaption), findsOne);

    // A model at ZDR is open, on a home that checks, and the caption goes.
    await openPicker(tester, zdrGlm, home: checks);
    expect(lockedRows(tester), [(flash, "closed"), (glm, "open")]);
    expect(find.text(modelsCaption), findsNothing);

    // On a home that sends directly, every model is open, at ZDR too.
    await openPicker(tester, zdrGlm, home: direct);
    expect(lockedRows(tester), [(flash, "open"), (glm, "open")]);
    expect(find.text(modelsCaption), findsNothing);

    // While the home's way is unknown, or the home is, no locks.
    for (final home in [unknown, null]) {
      await openPicker(tester, zdrGlm, home: home);
      expect(lockedRows(tester), [(flash, null), (glm, null)]);
      expect(find.text(modelsCaption), findsOne);
    }
  });

  testWidgets("in a chat with a level, the picker locks no model more "
      "privately than the chat", (tester) async {
    const flash = "DeepSeek V4.1 Flash 1214";
    const glm = "GLM 5.3";
    final checks = homeAt(HomeKind.cloud, PrivacyLevelView.tee);

    // A chat that went unchecked stays so, on a home that checks again.
    await openPicker(
      tester,
      models,
      home: checks,
      chatLevel: PrivacyLevelView.unchecked,
    );
    expect(lockedRows(tester), [(flash, "open"), (glm, "open")]);
    expect(find.text(modelsCaption), findsNothing);

    // A TEE chat shows each model's own.
    await openPicker(
      tester,
      zdrGlm,
      home: checks,
      chatLevel: PrivacyLevelView.tee,
    );
    expect(lockedRows(tester), [(flash, "closed"), (glm, "open")]);

    // On a home whose way is unknown, no locks, and the chat's own open lock
    // leaves out the caption.
    await openPicker(tester, models, chatLevel: PrivacyLevelView.unchecked);
    expect(lockedRows(tester), [(flash, null), (glm, null)]);
    expect(find.text(modelsCaption), findsNothing);
  });

  testWidgets("the chat's picker opens the models' prices, and closes back "
      "to its button", (tester) async {
    await openPicker(tester, models, open: false);
    // The button has focus, as when the keyboard opens the menu.
    final button = Focus.of(tester.element(find.text(models.first.name)));
    button.requestFocus();
    await tester.tap(find.byType(ModelPicker));
    await tester.pumpAndSettle();

    await tester.tap(find.text(pricesItem));
    await tester.pumpAndSettle();
    expect(find.text("Model prices"), findsOneWidget);
    expect(find.byType(ModelPrices), findsOneWidget);
    expect(find.text(modelsCaption), findsNothing);

    await tester.tap(find.byTooltip("Close"));
    await tester.pumpAndSettle();
    expect(find.byType(ModelPrices), findsNothing);
    expect(button.hasPrimaryFocus, isTrue);
  });

  testWidgets("the prices show each model's per 1,000 words over per million "
      "tokens, and what each kind of text is", (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: const Scaffold(
          body: SingleChildScrollView(child: ModelPrices(models: models)),
        ),
      ),
    );
    expectRow(tester, ["Model", "Reads", "Recent", "Writes"]);
    expectRow(tester, ["DeepSeek V4.1 Flash 1214", "1.3", "0.02", "3.0"]);
    expectRow(tester, ["900", "15", "2,175"]);
    expectRow(tester, ["GLM 5.3", "3.8", "0.9", "12.1"]);
    expect(find.text("Qwen 3.5 Coder"), findsNothing);
    // Each price per million tokens under its price per 1,000 words, both
    // by the column's right edge.
    for (final (words, tokens) in [("1.3", "900"), ("12.1", "8,625")]) {
      final over = tester.getRect(find.text(words));
      final under = tester.getRect(find.text(tokens));
      expect(under.top, greaterThanOrEqualTo(over.bottom), reason: tokens);
      expect(under.right, moreOrLessEquals(over.right), reason: tokens);
    }
    expect(
      tester.getRect(find.text("12.1")).right,
      moreOrLessEquals(tester.getRect(find.text("Writes").first).right),
    );
    for (final text in [
      "Models are priced in credits.",
      "credits per 1,000 words*",
      "credits per million tokens",
      "Reads",
      "(input)",
      "Reads is text that the model sees for the first time, such as your "
          "message, a file or a web page.",
      "(cached input)",
      "Recent is chat history that the model sees again. A model doesn't "
          "have a memory, so the whole chat is sent again each time the "
          "model replies or uses a tool. After a break of a few minutes to a "
          "few hours, the chat no longer counts as Recent, so you pay the "
          "Reads price for the chat once, at the next reply.",
      "(output)",
      "Writes is the model's reply, and the model's thinking before the "
          "reply.",
      "* Models charge by the token, not by the word. 1,000 words are about "
          "1,400 tokens.",
    ]) {
      expect(find.text(text), findsWidgets, reason: text);
    }
  });

  testWidgets("the prices fit a phone, with large text too", (tester) async {
    for (final scale in [1.0, 1.5, 2.0]) {
      sizeWindow(tester, 340, scale: scale);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: const Scaffold(
            body: SingleChildScrollView(
              padding: EdgeInsets.all(16),
              child: ModelPrices(models: models),
            ),
          ),
        ),
      );
      expect(tester.takeException(), isNull, reason: "$scale");
      // The table may scroll sideways; what is around it wraps.
      final note = tester.getRect(find.textContaining("* Models charge"));
      expect(note.right, lessThanOrEqualTo(340 - 16), reason: "$scale");
    }
  });

  testWidgets("Settings' menu shows each price against the cheapest's at 360 "
      "wide, the chosen name alone, and opens the models' prices", (
    tester,
  ) async {
    sizeWindow(tester, 360);
    final t = TestStore()..signIn();
    t.apply(
      const SettingsUpdate(
        settings: SettingsView(
          modelFixed: true,
          mode: ApprovalMode.ask,
          send: sendAsk,
          memory: true,
          about: aboutNothing,
          deposit: CheckingDepositView(),
          earlierDeposits: [],
          verification: unverified,
          version: "lexe.bot 0.1.2",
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
    const chosen = "DeepSeek V4.1 Flash 1214";
    // At the top, so the open menu has room for its caption above it.
    await tester.ensureVisible(find.text(chosen));
    await tester.pumpAndSettle();
    expect(find.text("Cheapest"), findsNothing);

    await tester.tap(find.text(chosen));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text(modelsCaption), findsOneWidget);
    // No locks: which home a new chat goes to isn't known here.
    expect(find.byType(LevelGlyph), findsNothing);
    // Each model's row with its price.
    expect(find.text("Cheapest"), findsOneWidget);
    expect(find.text("3.4x the price"), findsOneWidget);
    expect(find.text("Qwen 3.5 Coder"), findsNothing);
    // A price ends its row, or where the name leaves it no room, as the
    // default model's does in the tests' wide font, goes under the name.
    final glm = tester.getRect(find.text("GLM 5.3").last);
    final glmPrice = tester.getRect(find.text("3.4x the price"));
    expect(glmPrice.center.dy, moreOrLessEquals(glm.center.dy));
    expect(glmPrice.left, greaterThan(glm.right));
    final row = tester.getRect(find.text(chosen).last);
    final cheapest = tester.getRect(find.text("Cheapest").first);
    expect(cheapest.top, greaterThanOrEqualTo(row.bottom));

    t.dispatched.clear();
    await tester.tap(find.text(pricesItem));
    await tester.pumpAndSettle();
    expect(find.byType(ModelPrices), findsOneWidget);
    expect(t.dispatched, isEmpty);
  });
}
