// A reply names its model as the model picker does: by name while the
// provider lists its id, else by the id, as for a model since retired.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ModelView, ModelsUpdate, PrivacyLevelView, RunView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions;

import 'fixtures.dart';

void main() {
  testWidgets("by name once the list has its id, else by its id", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.openChat([userBlock("u", "Hi"), replyBlock("r", "Hello")]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: BlockListView(
            blocks: t.store.blocks,
            actions: BlockActions(
              dispatch: t.store.dispatch,
              send: (_) {},
              goOn: () {},
              picture: t.store.picture,
              attached: t.store.attached,
              report: t.store.reportReply,
              blocks: t.store.blocks,
              models: t.store.models,
              homes: t.store.homes,
              settings: t.store.settings,
              modelName: t.store.modelName,
              chat: "a",
              run: RunView.idle,
              onEdit: (_) {},
              onCredits: () {},
              onMemory: () {},
              onAbout: () {},
              onFile: (_, {folder = false}) {},
              onBrowser: ({required control}) {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // Before the provider's list arrives, and for a model it no longer
    // lists, the id.
    expect(find.text("deepseek-v4.1-flash"), findsOneWidget);
    t.apply(
      const ModelsUpdate(
        models: [
          ModelView(
            id: "glm-5-3",
            name: "GLM 5.3",
            default_: true,
            relativeCost: null,
            seesImages: false,
            level: PrivacyLevelView.tee,
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.text("deepseek-v4.1-flash"), findsOneWidget);

    // Once it lists the id, the name, as the picker shows it.
    t.apply(
      const ModelsUpdate(
        models: [
          ModelView(
            id: "deepseek-v4.1-flash",
            name: "DeepSeek V4.1 Flash (1017)",
            default_: true,
            relativeCost: null,
            seesImages: false,
            level: PrivacyLevelView.tee,
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.text("DeepSeek V4.1 Flash (1017)"), findsOneWidget);
    expect(find.text("deepseek-v4.1-flash"), findsNothing);
  });
}
