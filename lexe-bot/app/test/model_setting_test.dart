// Settings' model for new chats, at a small phone's width: its layout, and a
// model the server no longer lists.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        CheckingDepositView,
        ModelView,
        ModelsUpdate,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart';

/// The settings page at 360 wide, its model for new chats `model`, and
/// `models` offered.
Future<void> pumpSettings(
  WidgetTester tester, {
  String? model,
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
        modelFixed: false,
        mode: ApprovalMode.ask,
        send: sendAsk,
        memory: true,
        about: aboutNothing,
        deposit: const CheckingDepositView(),
        earlierDeposits: const [],
        verification: unverified,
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
}

const title = "Model for new chats";

void main() {
  testWidgets("at 360 wide, the label takes one line, the menu under it", (
    tester,
  ) async {
    await pumpSettings(
      tester,
      models: const [
        ModelView(
          id: "deepseek-v4.1-flash",
          name: "DeepSeek V4.1 Flash (1017)",
          default_: true,
          relativeCost: null,
          seesImages: false,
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

    final menu = find.text("Default (DeepSeek V4.1 Flash (1017))");
    expect(
      tester.getTopLeft(menu).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(label).dy),
    );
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
          name: "DeepSeek V4.1 Flash",
          default_: true,
          relativeCost: null,
          seesImages: true,
        ),
        ModelView(
          id: "glm-5-3",
          name: "GLM 5.3",
          default_: false,
          relativeCost: null,
          seesImages: false,
        ),
      ],
    );
    expect(tester.takeException(), isNull);
    expect(find.text("Default (DeepSeek V4.1 Flash)"), findsOne);
  });
}
