// Settings' model for new chats, at a small phone's width.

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

void main() {
  testWidgets("at 360 wide, the label takes one line, the menu under it", (
    tester,
  ) async {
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
    t.apply(
      const ModelsUpdate(
        models: [
          ModelView(
            id: "deepseek-v4.1-flash",
            name: "DeepSeek V4.1 Flash (1017)",
            default_: true,
            relativeCost: null,
            seesImages: false,
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: t.store, onChat: (_) {}),
        ),
      ),
    );

    const title = "Model for new chats";
    final label = find.text(title);
    await tester.scrollUntilVisible(
      label,
      200,
      scrollable: find.byType(Scrollable).first,
    );
    expect(tester.takeException(), isNull);

    // One line: its text's boxes all start at one height.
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
}
