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
    expect(find.text("Files kept on this device"), findsOneWidget);
    const why =
        "Files you open on Cloud can be kept on this device, so that they "
        "open while Cloud sleeps. Choose how much room they may take.";
    const room =
        "When they need more, the files opened longest ago are removed first.";
    expect(find.text(why), findsOneWidget);
    expect(find.text(room), findsOneWidget);
    final list = find.byType(OptionList<FileCache>);
    expect(
      [
        for (final (_, words)
            in tester.widget<OptionList<FileCache>>(list).options)
          words,
      ],
      ["None", "Up to 100 MB", "Up to 500 MB", "Up to 1 GB"],
    );
    expect(cache(), FileCache.mb100);

    // What the setting is for is above the options, and what happens when
    // the room runs out is under them.
    final none = find.widgetWithText(RawRadio<FileCache>, "None");
    final last = find.widgetWithText(RawRadio<FileCache>, "Up to 1 GB");
    expect(
      tester.getBottomLeft(find.text(why)).dy,
      lessThan(tester.getTopLeft(none).dy),
    );
    expect(
      tester.getTopLeft(find.text(room)).dy,
      greaterThan(tester.getBottomLeft(last).dy),
    );

    await tester.ensureVisible(none);
    await tester.pump();
    await tester.tap(none);
    await drawUntil(tester, () => cache() == FileCache.off, what: "None kept");

    // With nothing kept, nothing is removed, so only the first is said.
    await drawUntil(
      tester,
      () => find.text(room).evaluate().isEmpty,
      what: "the room's sentence gone",
    );
    expect(find.text(why), findsOneWidget);
  });
}
