// Settings' sections, and the menu of them in its app bar: the sections, with
// Sign-in's parts and each home under theirs, in the page's order, and an
// entry that scrolls its section to the top and focuses it, as a page on a
// phone and in a dialog on a desktop, by touch and by keyboard.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ApprovalMode, CheckingDepositView, SettingsUpdate, SettingsView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage, openSettings;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/chats.dart' show CreditsLabel;
import 'package:lexe_bot/widget/components.dart' show AccountNumber, PartTitle;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;

import 'fixtures.dart' show TestStore, aboutNothing, sendAsk, unverified;

const SettingsUpdate settings = SettingsUpdate(
  settings: SettingsView(
    modelFixed: false,
    mode: ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: aboutNothing,
    deposit: CheckingDepositView(),
    earlierDeposits: [],
    verification: unverified,
    version: "lexe.bot 0.1.2",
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

/// What makes `title` a heading to a screen reader.
Finder headerOf(Finder title) => find.ancestor(
  of: title,
  matching: find.byWidgetPredicate(
    (widget) => widget is Semantics && (widget.properties.header ?? false),
  ),
);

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
  testWidgets("the menu lists the sections in the page's order, Sign-in's "
      "parts and each home under theirs, and About you once the settings "
      "come", (tester) async {
    final t = await pumpSettings(tester, read: false);
    await openMenu(tester);
    expect(names(tester), [
      "Sign-in",
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "Agent",
      "Homes",
      "Cloud",
      "Work laptop",
      "Verification",
      "This device",
      "Delete account",
    ]);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    expect(entries, findsNothing);

    t.apply(settings);
    await tester.pump();
    await openMenu(tester);
    expect(names(tester), [
      "Sign-in",
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "About you",
      "Agent",
      "Homes",
      "Cloud",
      "Work laptop",
      "Verification",
      "This device",
      "Delete account",
    ]);

    // A part's or a home's entry is set in past a section's.
    double indent(String name) => tester
        .getTopLeft(find.descendant(of: entries, matching: find.text(name)))
        .dx;
    for (final under in [
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "Cloud",
    ]) {
      expect(indent(under), greaterThan(indent("Sign-in")), reason: under);
      expect(indent(under), indent("Work laptop"), reason: under);
    }
    for (final section in ["Homes", "Verification", "Delete account"]) {
      expect(indent(section), indent("Sign-in"), reason: section);
    }
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    // The page's headings are in the same order.
    final headings = [
      "Sign-in",
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "About you",
      "Agent",
      "Homes",
      "This device",
      "Appearance",
    ];
    final tops = [
      for (final heading in headings)
        tester.getTopLeft(find.text(heading).first).dy,
    ];
    expect(tops, [...tops]..sort());
  });

  testWidgets("each section but the first has a rule before it, and its name "
      "is a header, larger than its parts' titles", (tester) async {
    await pumpSettings(tester);
    double top(Finder finder) => tester.getTopLeft(finder).dy;
    double size(String title) =>
        tester.widget<Text>(find.text(title).first).style!.fontSize!;
    final named = ["Sign-in", "About you", "Agent", "Homes", "This device"];
    for (final name in named) {
      expect(headerOf(find.text(name)), findsOne, reason: name);
      expect(size(name), greaterThan(size("Password")), reason: name);
    }

    // The sections, those of one tile, which names them, too.
    final sections = [
      ...named.take(4),
      "Verification",
      "This device",
      "Lock",
      "Delete account",
    ];
    final tops = [for (final name in sections) top(find.text(name))];
    final rules = [
      for (var i = 0; i < sections.length - 1; i++)
        top(find.byType(Divider).at(i)),
    ];
    expect(find.byType(Divider), findsExactly(rules.length));
    for (final (i, rule) in rules.indexed) {
      expect(rule, greaterThan(tops[i]), reason: sections[i + 1]);
      expect(rule, lessThan(tops[i + 1]), reason: sections[i + 1]);
    }
  });

  testWidgets("a section's first part is nearer to the section's name than a "
      "later part is to what is above it", (tester) async {
    await pumpSettings(tester);
    double gap(Finder above, String part) =>
        tester.getTopLeft(find.text(part).first).dy -
        tester.getBottomLeft(above).dy;
    final later = gap(
      find.widgetWithText(OutlinedButton, "Change password"),
      "Recovery code",
    );
    expect(gap(find.text("Sign-in"), "Account number"), lessThan(later));
    expect(gap(find.text("Agent"), "Model for new chats"), lessThan(later));
    expect(gap(find.text("This device"), "Appearance"), lessThan(later));
  });

  testWidgets("a setting's name is written once, as its part's title, a "
      "header, and no row has it", (tester) async {
    await pumpSettings(tester);
    for (final name in [
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "Time zone",
      "Model for new chats",
      "Before the agent changes things",
      "Memory",
      "Appearance",
      "Copies of files",
    ]) {
      expect(find.text(name), findsOne, reason: name);
      expect(find.widgetWithText(PartTitle, name), findsOne, reason: name);
      expect(headerOf(find.text(name)), findsOne, reason: name);
    }
    // Nothing to say of it here, so no title either.
    expect(find.text("While you're away"), findsNothing);
  });

  testWidgets("two settings are further apart than a setting's choices, and "
      "the routines' row is set apart from the memory's", (tester) async {
    await pumpSettings(tester);
    double between(Finder above, Finder below) =>
        tester.getTopLeft(below).dy - tester.getBottomLeft(above).dy;
    final choices = between(find.text("Light"), find.text("Dark"));
    final settings = between(find.text("Dark"), find.text("Copies of files"));
    // Tiles of one part touch.
    final routines = between(
      find.widgetWithText(SwitchListTile, "Remember across chats"),
      find.widgetWithText(ListTile, "Your routines"),
    );
    expect(settings, greaterThan(choices + 4));
    expect(routines, greaterThan(0));
  });

  testWidgets("Sign-in has the account's number and email, its password, and "
      "its recovery code, each under its title, and no credit", (tester) async {
    await pumpSettings(tester);
    double top(Finder finder) => tester.getTopLeft(finder).dy;
    final order = [
      find.text("Sign-in"),
      find.text("Account number"),
      find.byType(AccountNumber),
      find.text("Email"),
      find.text("None"),
      find.widgetWithText(OutlinedButton, "Add"),
      find.text("Password"),
      find.widgetWithText(OutlinedButton, "Change password"),
      find.text("Recovery code"),
      find.widgetWithText(OutlinedButton, "Replace recovery code"),
      find.text("About you"),
    ];
    final tops = [for (final finder in order) top(finder)];
    expect(tops, [...tops]..sort());

    // The number and the email are drawn alike, and so are the buttons.
    TextStyle styleOf(Finder row) =>
        DefaultTextStyle.of(tester.element(row)).style;
    expect(styleOf(find.byType(AccountNumber)), styleOf(find.text("None")));
    double height(String label) =>
        tester.getSize(find.widgetWithText(OutlinedButton, label)).height;
    expect(height("Replace recovery code"), height("Change password"));

    // The password's form waits behind its button.
    expect(find.text("Current password"), findsNothing);

    // The credit is the chats', not Settings'.
    expect(find.text("Credits"), findsNothing);
    expect(find.byType(CreditsLabel), findsNothing);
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
        // Sign-in, Account number, Email, Password, Recovery code, About you,
        // Agent, Homes, Cloud, Work laptop.
        for (var i = 0; i < 10; i++) {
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

  testWidgets("a dialog sets the page in from its edges further than a phone "
      "does, its bar's buttons too, and scrolls from the margins", (
    tester,
  ) async {
    /// How far in from the page's left edge the account number's title and
    /// the bar's "Close" are, and from its right edge the menu's button.
    Future<List<double>> insets({required bool wide}) async {
      await pumpSettings(tester, wide: wide);
      final page = tester.getRect(find.byType(SettingsPage));
      expect(tester.getSize(find.byType(CustomScrollView)).width, page.width);
      return [
        tester.getTopLeft(find.text("Account number").first).dx - page.left,
        tester.getTopLeft(find.byIcon(wide ? LxIcons.close : LxIcons.back)).dx -
            page.left,
        page.right - tester.getTopRight(button).dx,
      ];
    }

    final dialog = await insets(wide: true);
    // Lined up with one another.
    expect(dialog.toSet(), hasLength(1));
    await tester.pumpWidget(const SizedBox.shrink());
    final phone = await insets(wide: false);
    for (final (i, inset) in dialog.indexed) {
      expect(inset, greaterThan(phone[i]));
    }
  });

  testWidgets("a part's entry scrolls the page until its title is at the "
      "top, and focuses it", (tester) async {
    await pumpSettings(tester);
    await openMenu(tester);
    await tester.tap(entry("Recovery code"));
    await tester.pumpAndSettle();

    final title = find.text("Recovery code");
    final heading = headerOf(title);
    expect(position(tester).pixels, greaterThan(0));
    expect(tester.getTopLeft(heading).dy, viewTop(tester));
    expect(hasFocus(tester, title), isTrue);
  });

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
