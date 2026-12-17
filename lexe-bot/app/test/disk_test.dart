// A cloud home's disk: its row in Settings, and the warning once it is
// almost full, there and in the home list, which opens the row, and nowhere
// else.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ComputerView,
        DiskView,
        DiskWarningView,
        HaltedHomeState,
        HomeKind,
        HomeView,
        HomesUpdate,
        OnlineHomeState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show ErrorCallout;
import 'package:lexe_bot/widget/components.dart' show UsageBar, WarningCallout;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart' show DiskRow, HaltNotice, HomeTile;

import 'fake.dart';
import 'fixtures.dart';

const online = OnlineHomeState(computer: ComputerView.ready);

/// A disk a third used, as the core says it.
const DiskView third = DiskView(
  label: "Disk",
  usage: "13 GB of 40 GB used",
  used: "13 GB",
  total: "40 GB",
  usedBytes: 13 << 30,
  totalBytes: 40 << 30,
  fraction: 0.325,
);

/// A disk almost full, as the core says it.
const DiskView full = DiskView(
  label: "Disk",
  usage: "37 GB of 40 GB used",
  used: "37 GB",
  total: "40 GB",
  usedBytes: 37 << 30,
  totalBytes: 40 << 30,
  fraction: 0.925,
  warning: DiskWarningView(
    title: "This computer's disk is almost full",
    body:
        "37 GB of 40 GB is used. Commands and saved files fail once it is "
        "full. Ask the agent to delete files you don't need.",
  ),
);

/// Settings, tall enough to build all of it, with the cloud home online and
/// its `disk`.
Future<TestStore> pumpSettings(WidgetTester tester, DiskView? disk) async {
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(HomesUpdate(homes: cloudIn(online, disk: disk)));
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: t.store, onChat: (_) {}),
      ),
    ),
  );
  await tester.pump();
  return t;
}

/// The app in a window of `size`, signed in, with `homes`.
Future<TestStore> pumpApp(
  WidgetTester tester,
  Size size,
  List<HomeView> homes,
) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(HomesUpdate(homes: homes));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

/// `finder`, within the cloud home's first tile: the sidebar's, or the
/// chats page's on a phone.
Finder inTile(Finder finder) => find
    .descendant(of: find.widgetWithText(HomeTile, "Cloud"), matching: finder)
    .first;

/// `finder`, within the disk's row.
Finder inRow(Finder finder) =>
    find.descendant(of: find.byType(DiskRow), matching: finder);

/// The disk's bar.
LinearProgressIndicator bar(WidgetTester tester) =>
    tester.widget(inRow(find.byType(LinearProgressIndicator)));

void main() {
  testWidgets("Settings shows the cloud home's disk: its label and use over "
      "a bar filled to the share used", (tester) async {
    await pumpSettings(tester, third);
    expect(inRow(find.text(third.label)), findsOne);
    expect(inRow(find.text(third.usage)), findsOne);
    final p = LxPalette.of(tester.element(find.byType(DiskRow)));
    expect(bar(tester).value, third.fraction);
    expect(bar(tester).color, p.foreground);
    expect(inRow(find.byType(WarningCallout)), findsNothing);

    // Under the cloud home's tile, before what it remembers: a home that
    // never said what it can connect has no connections to show.
    double top(Finder finder) => tester.getTopLeft(finder).dy;
    final row = top(find.byType(DiskRow));
    expect(row, greaterThan(top(find.text("Cloud"))));
    expect(find.text("Connections"), findsNothing);
    expect(row, lessThan(top(find.text("What it remembers").first)));
  });

  testWidgets("with no disk, no row", (tester) async {
    await pumpSettings(tester, null);
    expect(find.byType(DiskRow), findsNothing);
    expect(find.text(third.label), findsNothing);
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets("almost full, the bar takes the warning's tone, and the "
      "warning shows beside it in a warning's callout", (tester) async {
    await pumpSettings(tester, full);
    final p = LxPalette.of(tester.element(find.byType(DiskRow)));
    expect(bar(tester).value, full.fraction);
    expect(bar(tester).color, p.warning);

    final callout = inRow(find.byType(WarningCallout));
    for (final text in [full.warning!.title, full.warning!.body]) {
      expect(find.descendant(of: callout, matching: find.text(text)), findsOne);
    }
    expect(find.byType(ErrorCallout), findsNothing);
  });

  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("the home list says the warning's title alone, which opens "
        "Settings at the row ($window)", (tester) async {
      final t = await pumpApp(tester, size, cloudIn(online, disk: full));
      final warning = full.warning!;
      expect(inTile(find.text(warning.title)), findsOne);
      expect(find.text(warning.body), findsNothing);

      await tester.tap(inTile(find.text(warning.title)));
      await tester.pumpAndSettle();
      final settings = find.byType(SettingsPage);
      final view = find.descendant(
        of: settings,
        matching: find.byType(Scrollable),
      );
      final shown = tester.getRect(view.first);
      final row = tester.getRect(find.byType(DiskRow));
      expect(shown.top <= row.top && row.bottom <= shown.bottom, isTrue);
      // Beside the row, its tile doesn't say it again.
      expect(
        find.descendant(of: settings, matching: find.text(warning.title)),
        findsOne,
      );

      // It goes when the disk does.
      Navigator.of(tester.element(settings)).pop();
      await tester.pumpAndSettle();
      t.apply(HomesUpdate(homes: cloudIn(online, disk: third)));
      await tester.pump();
      expect(find.text(warning.title), findsNothing);
    });
  }

  testWidgets("a halted home's notice takes the warning's place", (
    tester,
  ) async {
    await pumpApp(
      tester,
      const Size(1280, 800),
      cloudIn(const HaltedHomeState(halt: halt), disk: full),
    );
    expect(inTile(find.byType(HaltNotice)), findsOne);
    expect(find.text(full.warning!.title), findsNothing);
  });

  testWidgets("a chat on it says nothing of the disk, and refuses "
      "nothing", (tester) async {
    final t = await pumpApp(
      tester,
      const Size(1280, 800),
      cloudIn(online, disk: full),
    );
    Finder inPane(Finder finder) =>
        find.descendant(of: find.byType(ChatPane), matching: finder);
    Future<void> expectQuiet() async {
      await tester.pump();
      for (final text in [full.warning!.title, full.warning!.body]) {
        expect(inPane(find.text(text)), findsNothing);
      }
      expect(inPane(find.byType(UsageBar)), findsNothing);
      expect(find.byType(SnackBar), findsNothing);
      final field = inPane(
        find.descendant(
          of: find.byType(Composer),
          matching: find.byType(TextField),
        ),
      );
      expect(tester.widget<TextField>(field).enabled, isNot(false));
    }

    // A new chat, then one with messages.
    await expectQuiet();
    t.openChat([userBlock("1", "Look at my notes")]);
    await expectQuiet();
  });

  test("on the fake, the cloud home's disk shows as each scenario has "
      "it", () async {
    for (final (scenario, warns) in [
      ("disk_third_used", false),
      ("disk_almost_full", true),
    ]) {
      final store = startFake(scenario);
      HomeView? cloud() => store.homes.value
          .where((home) => home.kind == HomeKind.cloud)
          .firstOrNull;
      await until(() => cloud()?.disk != null);
      final disk = cloud()!.disk!;
      expect(disk.label, "Disk");
      expect(disk.warning != null, warns, reason: scenario);
      expect(disk.fraction, disk.usedBytes / disk.totalBytes);
    }
  });
}
