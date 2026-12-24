// The copies of the cloud home's files that this device keeps: their size,
// in Settings, on the fake.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show FileCache, ReadySessionView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show OptionList;

import 'fake.dart';

void main() {
  testWidgets("are sized in Settings, among the device's, as the core keeps "
      "them", (tester) async {
    final store = (await tester.runAsync(() async {
      final store = startFake("signed_in");
      await until(() => store.session.value is ReadySessionView);
      return store;
    }))!;
    FileCache? cache() => switch (store.session.value) {
      ReadySessionView(:final account) => account.fileCache,
      _ => null,
    };
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: store, onChat: (_) {}),
        ),
      ),
    );
    await tester.pump();
    expect(find.text("Copies of files"), findsOneWidget);
    expect(
      find.text(
        "Files you open on Cloud stay on this device, so that they open while "
        "Cloud sleeps. When the copies run out of room, the files opened "
        "longest ago are removed first.",
      ),
      findsOneWidget,
    );
    final list = tester.widget<OptionList<FileCache>>(
      find.byType(OptionList<FileCache>),
    );
    expect(
      [for (final (_, words) in list.options) words],
      ["Off", "100 MB", "500 MB", "1 GB"],
    );
    expect(cache(), FileCache.mb100);

    final off = find.widgetWithText(RawRadio<FileCache>, "Off");
    await tester.ensureVisible(off);
    await tester.pump();
    await tester.tap(off);
    await drawUntil(tester, () => cache() == FileCache.off, what: "Off kept");
  });
}
