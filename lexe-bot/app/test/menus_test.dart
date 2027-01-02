import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ReadySessionView, SessionUpdate;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/menus.dart' show AppMenus, HomeCommands;

import 'fixtures.dart' show TestStore, readyAccount;

void main() {
  testWidgets(
    "the macOS menu opens the credit page",
    (tester) async {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.menu,
        (_) async => null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.menu,
          null,
        ),
      );
      var opened = 0;
      final t = TestStore()
        ..apply(
          const SessionUpdate(session: ReadySessionView(account: readyAccount)),
        );
      void none() {}
      await tester.pumpWidget(
        AppMenus(
          store: t.store,
          commands: HomeCommands(
            newChat: none,
            newIncognito: none,
            settings: none,
            routines: none,
            files: none,
            credits: () => opened++,
          ),
          child: const SizedBox(),
        ),
      );
      final bar = tester.widget<PlatformMenuBar>(find.byType(PlatformMenuBar));
      final items = bar.menus
          .whereType<PlatformMenu>()
          .expand((menu) => menu.menus)
          .expand(
            (item) => item is PlatformMenuItemGroup ? item.members : [item],
          );
      final credits = items.firstWhere((item) => item.label == "Credits…");
      credits.onSelected!();
      expect(opened, 1);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );
}
