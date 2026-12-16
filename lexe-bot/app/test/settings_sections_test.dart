// Settings' menu of its sections, in its app bar: the sections and each home
// in the page's order, and an entry that scrolls its section to the top and
// focuses it, as a page on a phone and in a dialog on a desktop, by touch
// and by keyboard.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ApprovalMode, CheckingDepositView, SettingsUpdate, SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage, openSettings;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;

import 'fixtures.dart' show TestStore, aboutNothing, sendAsk, unverified;

const SettingsUpdate settings = SettingsUpdate(
  settings: SettingsView(
    mode: ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: aboutNothing,
    deposit: CheckingDepositView(),
    earlierDeposits: [],
    verification: unverified,
  ),
);

/// Settings, signed in with the cloud home and a machine home, and with the
/// account's settings unless not `read`: a page in a phone's window, or, if
/// `wide`, a dialog in a desktop's, on a device that asks for `still`ness.
Future<TestStore> pumpSettings(
  WidgetTester tester, {
  bool wide = false,
  bool read = true,
  bool still = false,
}) async {
  final size = wide ? const Size(1280, 800) : const Size(390, 844);
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  if (read) t.apply(settings);
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(disableAnimations: still),
          child: child!,
        ),
        home: wide
            ? Builder(
                builder: (context) => TextButton(
                  onPressed: () =>
                      openSettings(context, t.store, onChat: (_) {}),
                  child: const Text("Open"),
                ),
              )
            : SettingsPage(store: t.store, onChat: (_) {}),
      ),
    ),
  );
  if (wide) {
    await tester.tap(find.text("Open"));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsOne);
  }
  return t;
}

/// The menu's entries.
final Finder entries = find.byWidgetPredicate(
  (widget) => widget is PopupMenuItem,
);

/// The menu's entry `name`.
Finder entry(String name) =>
    find.descendant(of: entries, matching: find.text(name));

/// Each entry's name, in the menu's order.
List<String> names(WidgetTester tester) => [
  for (final item in entries.evaluate())
    tester
        .widget<Text>(
          find.descendant(
            of: find.byWidget(item.widget),
            matching: find.byType(Text),
          ),
        )
        .data!,
];

/// The page's scrolling, which the dialog's or the page's bar is above.
ScrollPosition position(WidgetTester tester) => tester
    .state<ScrollableState>(
      find
          .descendant(
            of: find.byType(CustomScrollView),
            matching: find.byType(Scrollable),
          )
          .first,
    )
    .position;

/// The top of what the page scrolls.
double viewTop(WidgetTester tester) =>
    tester.getTopLeft(find.byType(CustomScrollView)).dy;

/// The tile of the home named `name`.
Finder tile(String name) => find.widgetWithText(HomeTile, name);

/// Whether the focus is the one `finder`'s widget is in: a button's own, or
/// a place's around it.
bool hasFocus(WidgetTester tester, Finder finder) =>
    FocusManager.instance.primaryFocus == Focus.maybeOf(tester.element(finder));

/// The node each focus event sent to a screen reader names, in order.
List<int> screenReaderFocus(WidgetTester tester) {
  final nodes = <int>[];
  tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler<Object?>(
    SystemChannels.accessibility,
    (message) async {
      final event = message! as Map<Object?, Object?>;
      if (event["type"] == "focus") nodes.add(event["nodeId"]! as int);
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
      SystemChannels.accessibility,
      null,
    ),
  );
  return nodes;
}

Future<void> openMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip("Sections"));
  await tester.pumpAndSettle();
}

/// The menu's button.
final Finder button = find.byIcon(LxIcons.menu);

/// Tabs until the focus is on the menu's button.
Future<void> tabToMenu(WidgetTester tester) async {
  for (var i = 0; i < 5 && !hasFocus(tester, button); i++) {
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
  }
  expect(hasFocus(tester, button), isTrue);
}

void main() {
  testWidgets("the menu lists the sections in the page's order, each home "
      "under Homes, and About you once the settings come", (tester) async {
    final t = await pumpSettings(tester, read: false);
    await openMenu(tester);
    expect(names(tester), [
      "Account",
      "Agent",
      "Password",
      "Homes",
      "Cloud",
      "Work laptop",
      "Appearance",
      "Security",
      "Delete account",
    ]);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(entries, findsNothing);

    t.apply(settings);
    await tester.pump();
    await openMenu(tester);
    final sections = [
      "Account",
      "About you",
      "Agent",
      "Password",
      "Homes",
      "Appearance",
      "Security",
    ];
    expect(names(tester), [
      ...sections.take(5),
      "Cloud",
      "Work laptop",
      ...sections.skip(5),
      "Delete account",
    ]);

    // The page's headings, in capitals, are in the same order.
    final tops = [
      for (final section in sections)
        tester.getTopLeft(find.text(section.toUpperCase())).dy,
    ];
    expect(tops, [...tops]..sort());

    // A home's entry is set in past a section's.
    double indent(String name) => tester
        .getTopLeft(find.descendant(of: entries, matching: find.text(name)))
        .dx;
    expect(indent("Cloud"), greaterThan(indent("Homes")));
    expect(indent("Work laptop"), indent("Cloud"));
    expect(indent("Delete account"), indent("Homes"));
  });

  for (final wide in [false, true]) {
    final layout = wide ? "in a dialog, by keyboard" : "on a phone, by touch";
    testWidgets("a home's entry scrolls the page until the home's tile is at "
        "its top, and focuses it ($layout)", (tester) async {
      final semantics = tester.ensureSemantics();
      final focused = screenReaderFocus(tester);
      await pumpSettings(tester, wide: wide);
      expect(position(tester).pixels, 0);

      if (wide) {
        await tabToMenu(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(entries, findsAtLeast(10));
        // Account, About you, Agent, Password, Homes, Cloud, Work laptop.
        for (var i = 0; i < 7; i++) {
          await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
          await tester.pump();
        }
        expect(hasFocus(tester, entry("Work laptop")), isTrue);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      } else {
        await openMenu(tester);
        await tester.tap(entry("Work laptop"));
      }
      await tester.pump();
      // Scrolled smoothly, under way after a frame.
      await tester.pump(const Duration(milliseconds: 100));
      final under = tester.getTopLeft(tile("Work laptop")).dy;
      expect(under, greaterThan(viewTop(tester)));
      await tester.pumpAndSettle();

      expect(entries, findsNothing);
      expect(tester.getTopLeft(tile("Work laptop")).dy, viewTop(tester));
      expect(hasFocus(tester, tile("Work laptop")), isTrue);
      expect(focused, [tester.getSemantics(tile("Work laptop")).id]);
      semantics.dispose();
    });
  }

  testWidgets("the last section scrolls the page as far as it goes, at once "
      "where the device asks for less motion", (tester) async {
    for (final still in [false, true]) {
      await pumpSettings(tester, still: still);
      await openMenu(tester);
      await tester.tap(entry("Delete account"));
      await tester.pump();
      await tester.pump();
      final there = position(tester).pixels == position(tester).maxScrollExtent;
      expect(there, still);
      await tester.pumpAndSettle();

      final scrolled = position(tester);
      expect(scrolled.maxScrollExtent, greaterThan(0));
      expect(scrolled.pixels, scrolled.maxScrollExtent);
      expect(
        hasFocus(tester, find.widgetWithText(ListTile, "Delete account")),
        isTrue,
      );
    }
  });

  testWidgets("Escape closes the menu, going nowhere, and leaves the focus "
      "on its button", (tester) async {
    await pumpSettings(tester, wide: true);
    await tabToMenu(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(entries, findsAtLeast(10));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(entries, findsNothing);
    // The dialog stays open.
    expect(find.byType(Dialog), findsOne);
    expect(position(tester).pixels, 0);
    expect(hasFocus(tester, button), isTrue);
  });
}
