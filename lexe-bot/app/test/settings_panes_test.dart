// Settings' desktop layout: the navbar of its sections and subsections, the
// page of the chosen section, which subsection the navbar marks, and where
// the links into Settings go.

import 'dart:async' show unawaited;
import 'dart:convert' show jsonDecode;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        ConfirmView,
        ErrorKind,
        ErrorView,
        HaltedHomeState,
        HomeConnectView,
        HomeView,
        HomesUpdate,
        KeptDepositView,
        MemoryEntryView,
        MemoryView,
        ModelView,
        ModelsUpdate,
        NextComputer,
        NoComputerHomeState,
        PrivacyLevelView,
        ReadyConnectableView,
        SendMode,
        SendView,
        SettingsUpdate,
        SettingsView,
        UnreachableHomeState,
        WakeStep,
        WakingHomeState;
import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart'
    show FontLoader, LogicalKeyboardKey, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show ChangePasswordForm;
import 'package:lexe_bot/route/verification.dart' show VerificationPage;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart' show AccountNumber;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;
import 'package:lexe_bot/widget/panes.dart' show CardTitle, SectionPanes;
import 'package:lexe_bot/widget/pick_menu.dart' show PickCaption;
import 'package:lexe_bot/widget/secrets.dart' show HomeSecrets;

import 'fixtures.dart'
    show TestStore, aboutNothing, cloudIn, halt, homes, unverified;
import 'settings_fixture.dart' show openLegacySettings, openLegacyVerification;

/// The account's settings, with every card that Agent may have.
const SettingsUpdate settings = SettingsUpdate(
  settings: SettingsView(
    modelFixed: false,
    mode: ApprovalMode.ask,
    send: SendView(
      mode: SendMode.ask,
      label: "Before the agent sends mail",
      detail: "It asks before it sends.",
      mail: "",
      confirm: ConfirmView(title: "", body: "", action: ""),
    ),
    memory: true,
    about: aboutNothing,
    deposit: KeptDepositView(expiresAt: 1800000000),
    earlierDeposits: [],
    verification: unverified,
    version: "lexe.bot 0.1.2",
  ),
);

/// Each section's subsections, in its page's order.
const Map<String, List<String>> sections = {
  "Account": [
    "Account number",
    "Email",
    "Password",
    "Recovery code",
    "About you",
  ],
  "Agent": ["Model for new chats", "Approvals", "While you're away", "Memory"],
  "Homes": ["Cloud", "Work laptop"],
  "This device": [
    "Appearance",
    "Files kept on this device",
    "Lock and sign out",
  ],
  "Verification": [
    "Cloud",
    "The key service",
    "The models",
    "What Lexe's servers hold",
    "Check for yourself",
  ],
};

/// `home` with a memory, which has the button "Clear" under it, and with
/// `connect`, if given.
HomeView remembering(HomeView home, {HomeConnectView? connect}) => HomeView(
  id: home.id,
  kind: home.kind,
  name: home.name,
  selected: home.selected,
  connections: home.connections,
  connectors: home.connectors,
  connect: connect ?? home.connect,
  newChat: home.newChat,
  files: home.files,
  memory: const MemoryView(
    text: "Likes tea",
    entries: [MemoryEntryView(id: "tea", text: "Likes tea")],
    len: 9,
    maxLen: 8000,
  ),
  secrets: home.secrets,
  state: home.state,
);

/// A window as the app opens it.
const Size desktop = Size(1280, 820);

void resize(WidgetTester tester, Size size) {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// Settings, opened by `open` in a window of `size`, signed in with the cloud
/// home and a machine home.
Future<TestStore> pump(
  WidgetTester tester, {
  Size size = desktop,
  bool still = false,
  Future<void> Function(BuildContext context, TestStore t)? open,
}) async {
  resize(tester, size);
  final t = TestStore()
    ..signIn()
    ..apply(settings);
  open ??= (context, t) => openLegacySettings(context, t.store, onChat: (_) {});
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(disableAnimations: still),
          child: child!,
        ),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => open!(context, t),
            child: const Text("Open"),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open"));
  await tester.pumpAndSettle();
  return t;
}

final Finder panes = find.byType(SectionPanes);

/// The navbar's scrolling list of rows.
final Finder navbar = find.descendant(
  of: panes,
  matching: find.byType(SingleChildScrollView),
);

/// The page's scrolling.
final Finder pageView = find.descendant(
  of: panes,
  matching: find.byType(CustomScrollView),
);

/// The navbar's row `name`.
Finder row(String name) => find.ancestor(
  of: find.descendant(of: navbar, matching: find.text(name)),
  matching: find.byType(InkWell),
);

/// The navbar's rows' words, in order.
List<String> rows(WidgetTester tester) => [
  for (final text in tester.widgetList<Text>(
    find.descendant(of: navbar, matching: find.byType(Text)),
  ))
    text.data!,
];

/// The subsections in bold in the navbar.
List<String> marked(WidgetTester tester) => [
  for (final text in tester.widgetList<Text>(
    find.descendant(of: navbar, matching: find.byType(Text)),
  ))
    if (text.style!.fontVariations!.contains(Fonts.weightSemiBold)) text.data!,
];

/// The titles of the page's cards.
List<String> titles(WidgetTester tester) => [
  for (final title in find.byType(CardTitle).evaluate())
    tester
        .widget<Text>(
          find
              .descendant(
                of: find.byWidget(title.widget),
                matching: find.byType(Text),
              )
              .first,
        )
        .data!,
];

/// The card title `name` on the page.
Finder title(String name) =>
    find.ancestor(of: find.text(name), matching: find.byType(CardTitle));

/// The card that `name` is the title of.
Finder card(String name) =>
    find.ancestor(of: title(name), matching: find.byType(Material)).first;

ScrollPosition position(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: pageView, matching: find.byType(Scrollable)).first,
    )
    .position;

double viewTop(WidgetTester tester) => tester.getTopLeft(pageView).dy;

Future<void> choose(WidgetTester tester, String name) async {
  await tester.tap(row(name).first);
  await tester.pumpAndSettle();
}

/// Turns the mouse's wheel over the page, by `pixels` down.
Future<void> wheel(WidgetTester tester, double pixels) async {
  final mouse = TestPointer(1, PointerDeviceKind.mouse)
    ..hover(tester.getCenter(pageView));
  await tester.sendEventToBinding(mouse.scroll(Offset(0, pixels)));
  await tester.pump();
  await tester.pump();
}

/// Scrolls the page to `pixels` by the wheel.
Future<void> scrollTo(WidgetTester tester, double pixels) async {
  await wheel(tester, pixels - position(tester).pixels);
  expect(position(tester).pixels, closeTo(pixels, 0.01));
}

bool hasFocus(WidgetTester tester, Finder finder) =>
    FocusManager.instance.primaryFocus == Focus.maybeOf(tester.element(finder));

void main() {
  testWidgets("the navbar lists the five sections, and under the chosen one "
      "its subsections, as its page has them", (tester) async {
    await pump(tester);
    for (final MapEntry(key: chosen, value: subsections) in sections.entries) {
      await choose(tester, chosen);
      expect(rows(tester), [
        for (final name in sections.keys) ...[
          name,
          if (name == chosen) ...subsections,
        ],
      ]);
      expect(titles(tester), subsections);
      final tops = [
        for (final title in find.byType(CardTitle).evaluate())
          tester.getTopLeft(find.byWidget(title.widget)).dy,
      ];
      expect(tops, [...tops]..sort());
    }
  });

  testWidgets("a card without a title is on the page alone", (tester) async {
    await pump(tester);
    await choose(tester, "Agent");
    expect(find.text("Your routines"), findsOne);
    expect(rows(tester), isNot(contains("Your routines")));
  });

  testWidgets("choosing a section shows its cards alone, from the top", (
    tester,
  ) async {
    await pump(tester);
    expect(titles(tester), sections["Account"]);
    await scrollTo(tester, 200);

    await choose(tester, "Homes");
    expect(position(tester).pixels, 0);
    expect(titles(tester), sections["Homes"]);
    expect(find.byType(HomeTile), findsExactly(2));
    expect(find.byType(AccountNumber), findsNothing);
  });

  testWidgets("another section keeps what the user typed, and so does a "
      "window that narrows to one page and widens again", (tester) async {
    await pump(tester);
    // A new memory's card stands first.
    Finder memory() => find
        .descendant(
          of: find.byType(HomeMemory).first,
          matching: find.byType(TextField),
        )
        .first;
    await choose(tester, "Homes");
    await tester.tap(find.text("Add a memory").first);
    await tester.pumpAndSettle();
    await tester.enterText(memory(), "Likes tea");
    await choose(tester, "Account");
    expect(find.byType(HomeMemory), findsNothing);
    await choose(tester, "Homes");
    expect(find.text("Likes tea"), findsOne);

    resize(tester, const Size(900, 820));
    await tester.pumpAndSettle();
    expect(panes, findsNothing);
    expect(find.text("Likes tea"), findsOne);
    resize(tester, desktop);
    await tester.pumpAndSettle();
    expect(find.text("Likes tea"), findsOne);
  });

  testWidgets("a window that narrows to one page and widens again leaves a "
      "screen reader each home's blocks, a button among them", (tester) async {
    final t = await pump(tester);
    t.apply(HomesUpdate(homes: [for (final home in homes) remembering(home)]));
    await tester.pumpAndSettle();
    await choose(tester, "Homes");

    resize(tester, const Size(900, 820));
    await tester.pumpAndSettle();
    resize(tester, desktop);
    await tester.pumpAndSettle();
    expect(panes, findsOne);
    expect(find.bySemanticsLabel("Clear"), findsExactly(2));
  });

  testWidgets("a window that narrows to one page and widens again keeps what "
      "the user typed in each of a home's blocks, a button among them", (
    tester,
  ) async {
    final t = await pump(tester);
    // Each home with a service to add by its address also.
    t.apply(
      HomesUpdate(
        homes: [
          for (final home in homes)
            remembering(
              home,
              connect: const HomeConnectView(
                can: ReadyConnectableView(providers: []),
                listed: [],
              ),
            ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await choose(tester, "Homes");

    // The first home's first field in a block.
    Finder field(Type block) => find
        .descendant(
          of: find.byType(block).first,
          matching: find.byType(TextField),
        )
        .first;
    Future<void> press(Finder button) async {
      await Scrollable.ensureVisible(tester.element(button), alignment: 0.5);
      await tester.pumpAndSettle();
      await tester.tap(button);
      await tester.pumpAndSettle();
    }

    // Until the field has brought its caret into view, which else scrolls
    // the next button away again.
    Future<void> type(Type block, String text) async {
      await tester.enterText(field(block), text);
      await tester.pumpAndSettle();
    }

    await press(find.text("Add").first);
    await type(HomeConnections, "https://mcp.example.com");
    // A new memory's card stands first.
    await press(find.text("Add a memory").first);
    await type(HomeMemory, "Likes tea and coffee");
    await press(find.text("Add a secret"));
    await type(HomeSecrets, "github");

    for (final (size, paned) in [
      (const Size(900, 820), false),
      (desktop, true),
    ]) {
      resize(tester, size);
      await tester.pumpAndSettle();
      expect(panes, paned ? findsOne : findsNothing);
      for (final typed in [
        "https://mcp.example.com",
        "Likes tea and coffee",
        "github",
      ]) {
        expect(
          find.byWidgetPredicate(
            (widget) =>
                widget is EditableText && widget.controller.text == typed,
          ),
          findsOne,
        );
      }
    }
  });

  testWidgets("a click on a subsection brings its card to the top, focuses "
      "its title, and marks it until the user scrolls", (tester) async {
    await pump(tester);
    await choose(tester, "Verification");
    await tester.tap(row("The models"));
    // On its way, the mark doesn't pass through those between.
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 40));
      expect(marked(tester), ["The models"]);
    }
    await tester.pumpAndSettle();
    final there = tester.getTopLeft(title("The models")).dy;
    expect(there - viewTop(tester), closeTo(30, 1));
    expect(
      hasFocus(
        tester,
        find.descendant(
          of: title("The models"),
          matching: find.text("The models"),
        ),
      ),
      isTrue,
    );

    await choose(tester, "Homes");
    await tester.tap(row("Work laptop"));
    await tester.pumpAndSettle();
    // Too near the end to reach the top.
    expect(position(tester).pixels, position(tester).maxScrollExtent);
    expect(marked(tester), ["Work laptop"]);
    await scrollTo(tester, 0);
    expect(marked(tester), ["Cloud"]);
  });

  testWidgets("one too near the end to reach the top stays marked, until the "
      "user scrolls back past it", (tester) async {
    await pump(tester, size: const Size(1280, 950));
    await tester.tap(row("Recovery code"));
    await tester.pumpAndSettle();
    final end = position(tester).maxScrollExtent;
    expect(position(tester).pixels, end);
    final top = tester.getTopLeft(card("Recovery code")).dy;
    expect(top - viewTop(tester), greaterThan(50));
    expect(marked(tester), ["Recovery code"]);

    // A nudge says nothing.
    await scrollTo(tester, end - 20);
    expect(marked(tester), ["Recovery code"]);
    await scrollTo(tester, 0);
    expect(marked(tester), ["Account number"]);
  });

  testWidgets("a scroll of the user's on the way stops it there, and the mark "
      "follows theirs from then on", (tester) async {
    await pump(tester);
    await choose(tester, "Verification");
    const goal = "What Lexe's servers hold";
    await tester.tap(row(goal));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    final under = position(tester).pixels;
    expect(under, greaterThan(100));
    expect(marked(tester), [goal]);

    await wheel(tester, -60);
    expect(position(tester).pixels, closeTo(under - 60, 0.01));
    await tester.pumpAndSettle();
    // It stays where they left it, under what is in view there.
    expect(position(tester).pixels, closeTo(under - 60, 0.01));
    expect(marked(tester), isNot([goal]));

    final seen = [marked(tester).single];
    final end = position(tester).maxScrollExtent;
    while (position(tester).pixels < end) {
      await wheel(tester, 20);
      final mark = marked(tester).single;
      if (seen.last != mark) seen.add(mark);
    }
    final all = sections["Verification"]!;
    expect(seen, all.sublist(all.indexOf(seen.first)));
  });

  testWidgets("it goes at once where the device asks for less motion", (
    tester,
  ) async {
    await pump(tester, still: true);
    await choose(tester, "Verification");
    await tester.tap(row("The key service"));
    await tester.pump();
    final there = position(tester).pixels;
    expect(there, greaterThan(0));
    await tester.pumpAndSettle();
    expect(position(tester).pixels, there);
    expect(marked(tester), ["The key service"]);
  });

  testWidgets("scrolling marks each subsection once, in order, both ways", (
    tester,
  ) async {
    await pump(tester, size: const Size(1280, 700));
    for (final MapEntry(key: chosen, value: subsections) in sections.entries) {
      await choose(tester, chosen);
      final end = position(tester).maxScrollExtent;
      expect(end, greaterThan(1), reason: chosen);
      final down = <String>[];
      final up = <String>[];
      Future<void> look(double pixels, List<String> seen) async {
        await scrollTo(tester, pixels);
        final mark = marked(tester).single;
        if (seen.isEmpty || seen.last != mark) seen.add(mark);
      }

      for (var at = 0.0; at < end; at += 5) {
        await look(at, down);
      }
      await look(end, down);
      for (var at = end; at > 0; at -= 5) {
        await look(at, up);
      }
      await look(0, up);
      expect(down, subsections, reason: chosen);
      expect(up, subsections.reversed, reason: chosen);
    }
  });

  testWidgets("a page with no room to scroll marks none, and one does again "
      "once the window is short", (tester) async {
    const tall = Size(1280, 2400);
    await pump(tester, size: tall);
    expect(position(tester).maxScrollExtent, 0);
    expect(marked(tester), isEmpty);
    await tester.tap(row("Password"));
    await tester.pumpAndSettle();
    expect(marked(tester), isEmpty);
    // The click still takes the keyboard there.
    expect(
      hasFocus(
        tester,
        find.descendant(of: title("Password"), matching: find.text("Password")),
      ),
      isTrue,
    );

    resize(tester, desktop);
    await tester.pumpAndSettle();
    expect(marked(tester), ["Account number"]);
    resize(tester, tall);
    await tester.pumpAndSettle();
    expect(marked(tester), isEmpty);
  });

  testWidgets("a card that comes gives the page room to scroll, and a mark", (
    tester,
  ) async {
    final t = await pump(tester);
    await choose(tester, "Homes");
    final homes = t.store.homes.value;
    t.apply(HomesUpdate(homes: [homes.first]));
    await tester.pumpAndSettle();
    expect(rows(tester), isNot(contains("Work laptop")));
    // As tall as one home's page is.
    resize(tester, desktop);
    await tester.pumpAndSettle();
    final scroll = position(tester);
    final page = scroll.maxScrollExtent + scroll.viewportDimension;
    resize(tester, Size(1280, (page + 1) / 0.85));
    await tester.pumpAndSettle();
    expect(marked(tester), isEmpty);

    t.apply(HomesUpdate(homes: homes));
    await tester.pumpAndSettle();
    expect(rows(tester), contains("Work laptop"));
    expect(marked(tester), ["Cloud"]);
  });

  testWidgets("nothing in the navbar moves as the bold passes, and none of "
      "its words is cut in bold that isn't in regular", (tester) async {
    // The app's own letters, which are wider in bold.
    await tester.runAsync(() async {
      final manifest = await rootBundle.loadString("FontManifest.json");
      for (final family in jsonDecode(manifest) as List<Object?>) {
        final {"family": name as String, "fonts": fonts as List<Object?>} =
            family! as Map<String, Object?>;
        final loader = FontLoader(name);
        for (final font in fonts) {
          final asset = (font! as Map<String, Object?>)["asset"]! as String;
          loader.addFont(rootBundle.load(asset));
        }
        await loader.load();
      }
    });
    await pump(tester, size: const Size(1280, 700));
    bool cut(String name) => tester
        .renderObject<RenderParagraph>(
          find.descendant(
            of: find.descendant(of: navbar, matching: find.text(name)),
            matching: find.byType(RichText),
          ),
        )
        .didExceedMaxLines;

    for (final MapEntry(key: chosen, value: subsections) in sections.entries) {
      await choose(tester, chosen);
      List<(Rect, Offset)> places() => [
        for (final name in rows(tester))
          (
            tester.getRect(row(name).first),
            tester.getTopLeft(
              find.descendant(of: navbar, matching: find.text(name)),
            ),
          ),
      ];
      final before = places();
      for (final name in subsections) {
        await tester.tap(row(name));
        await tester.pumpAndSettle();
        expect(marked(tester), [name]);
        expect(places(), before, reason: name);
        expect(cut(name), isFalse, reason: name);
      }
    }
  });

  group("as the section changes, the lists of subsections slide", () {
    /// How far down each section's row is, by its name.
    Map<String, double> tops(WidgetTester tester) => {
      for (final name in sections.keys)
        name: tester.getTopLeft(row(name).first).dy,
    };

    /// The words that show in the navbar, if only in part.
    Set<String> shown(WidgetTester tester) => {
      for (final name in rows(tester))
        if (row(
              name,
            ).hitTestable(at: Alignment.bottomCenter).evaluate().isNotEmpty ||
            row(
              name,
            ).hitTestable(at: Alignment.topCenter).evaluate().isNotEmpty)
          name,
    };

    const half = Duration(milliseconds: 100);

    testWidgets("both at once, with the rows under them", (tester) async {
      await pump(tester);
      final before = tops(tester);
      await tester.tap(row("Homes"));
      await tester.pump();
      expect(tops(tester), before);

      await tester.pump(half);
      final between = tops(tester);
      // The last of the old list has gone up least far, and the last of the
      // new one is out first.
      final edge = tester.getBottomLeft(row("Account").first).dy;
      expect(tester.getTopLeft(row("Account number")).dy, lessThan(edge));
      expect(tester.getTopLeft(row("About you")).dy, greaterThan(edge));
      final under = tester.getBottomLeft(row("Homes").first).dy;
      expect(tester.getTopLeft(row("Cloud")).dy, lessThan(under));
      expect(tester.getBottomLeft(row("Work laptop")).dy, greaterThan(under));

      await tester.pump(half);
      final after = tops(tester);
      // The old list, with no height left, goes with the next frame.
      await tester.pump(const Duration(milliseconds: 1));
      for (final name in sections.keys) {
        expect(
          between[name],
          closeTo((before[name]! + after[name]!) / 2, 0.5),
          reason: name,
        );
      }
      expect(after["Agent"], lessThan(before["Agent"]!));
      expect(rows(tester), [
        "Account",
        "Agent",
        "Homes",
        ...sections["Homes"]!,
        "This device",
        "Verification",
      ]);
      await tester.pumpAndSettle();
      expect(tops(tester), after);
    });

    testWidgets("in one frame where the device asks for less motion", (
      tester,
    ) async {
      await pump(tester, still: true);
      await tester.tap(row("Homes"));
      await tester.pump();
      final after = tops(tester);
      expect(shown(tester), {...sections.keys, ...sections["Homes"]!});
      expect(rows(tester), hasLength(7));
      await tester.pumpAndSettle();
      expect(tops(tester), after);
    });

    testWidgets("from where they are when another is chosen on the way", (
      tester,
    ) async {
      await pump(tester);
      for (final (name, wait) in [("Agent", 100), ("Homes", 60)]) {
        await tester.tap(row(name));
        await tester.pump();
        await tester.pump(Duration(milliseconds: wait));
      }
      // Three on their way. Back to one that is sliding away.
      expect(rows(tester).toSet(), {
        ...sections.keys,
        ...sections["Account"]!,
        ...sections["Agent"]!,
        ...sections["Homes"]!,
      });
      for (final name in ["Agent", "Account", "Verification", "Homes"]) {
        final before = tops(tester);
        await tester.tap(row(name).first);
        await tester.pump();
        expect(tops(tester), before, reason: name);
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.pumpAndSettle();
      expect(rows(tester), hasLength(7));
      expect(shown(tester), {...sections.keys, ...sections["Homes"]!});
      expect(titles(tester), sections["Homes"]);
    });

    testWidgets("and one that slides away keeps its mark, and takes no "
        "pointer, no focus and no screen reader", (tester) async {
      final semantics = tester.ensureSemantics();
      await pump(tester);
      await tester.tap(row("Recovery code"));
      await tester.pumpAndSettle();
      expect(marked(tester), ["Recovery code"]);

      await tester.tap(row("Homes"));
      await tester.pump();
      expect(marked(tester), contains("Recovery code"));
      await tester.pump(half);
      expect(marked(tester), contains("Recovery code"));
      expect(marked(tester), isNot(contains("Account number")));

      // It is there to see, but a tap on it does nothing.
      expect(row("About you"), findsOne);
      await tester.tapAt(
        tester.getBottomLeft(row("About you")) + const Offset(60, -4),
      );
      expect(find.semantics.byLabel("About you"), findsNothing);
      expect(find.semantics.byLabel("Work laptop"), findsAny);

      // Shift and Tab goes past it, from Homes to Agent and Account.
      Future<void> back() async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      }

      Finder label(String name) =>
          find.descendant(of: navbar, matching: find.text(name));
      expect(hasFocus(tester, label("Homes")), isTrue);
      await back();
      await tester.pump();
      expect(hasFocus(tester, label("Agent")), isTrue);
      await back();
      await tester.pump();
      expect(row("About you"), findsOne);
      expect(hasFocus(tester, label("Account")), isTrue);

      await tester.pumpAndSettle();
      expect(titles(tester), sections["Homes"]);
      expect(position(tester).pixels, 0);
      semantics.dispose();
    });

    testWidgets("but not as Settings opens, at a section or not", (
      tester,
    ) async {
      final t = await pump(tester);
      final context = tester.element(find.text("Open"));
      for (final (open, section) in [
        (() => openLegacySettings(context, t.store, onChat: (_) {}), "Account"),
        (() => openLegacyVerification(context, t.store), "Verification"),
      ]) {
        await tester.tap(find.byTooltip("Close"));
        await tester.pumpAndSettle();
        unawaited(open());
        await tester.pump();
        final first = tops(tester);
        final listed = rows(tester);
        expect(listed, containsAll(sections[section]!));
        for (final name in listed) {
          expect(tester.getSize(row(name).first).height, greaterThan(20));
        }
        await tester.pump(half);
        expect(tops(tester), first);
        await tester.pumpAndSettle();
        expect(tops(tester), first);
        expect(rows(tester), listed);
      }
    });
  });

  group("a link into Settings goes to its target", () {
    testWidgets("a home", (tester) async {
      await pump(
        tester,
        // Short, so that the last home reaches the top.
        size: const Size(1280, 500),
        open: (context, t) => openLegacySettings(
          context,
          t.store,
          onChat: (_) {},
          homeOf: "laptop",
        ),
      );
      expect(titles(tester), sections["Homes"]);
      final top = tester.getTopLeft(card("Work laptop")).dy;
      expect(top - viewTop(tester), closeTo(5, 1));
      expect(hasFocus(tester, find.byType(HomeTile).last), isTrue);
      expect(marked(tester), ["Work laptop"]);
    });

    testWidgets("what a home remembers", (tester) async {
      final t = await pump(
        tester,
        open: (context, t) => openLegacySettings(
          context,
          t.store,
          onChat: (_) {},
          memoryOf: t.store.homes.value.first.id,
        ),
      );
      expect(titles(tester), sections["Homes"]);
      final memory = tester.getRect(find.byType(HomeMemory).first);
      expect(
        tester.widget<HomeMemory>(find.byType(HomeMemory).first).home.id,
        t.store.homes.value.first.id,
      );
      final view = tester.getRect(pageView);
      expect(memory.top, greaterThanOrEqualTo(view.top));
      expect(memory.bottom, lessThanOrEqualTo(view.bottom));
    });

    testWidgets("About you", (tester) async {
      await pump(
        tester,
        size: const Size(1280, 500),
        open: (context, t) =>
            openLegacySettings(context, t.store, onChat: (_) {}, about: true),
      );
      expect(titles(tester), sections["Account"]);
      expect(marked(tester), ["About you"]);
      expect(
        hasFocus(
          tester,
          find.descendant(
            of: title("About you"),
            matching: find.text("About you"),
          ),
        ),
        isTrue,
      );
    });

    testWidgets("Verification, a page of its own where there is no navbar", (
      tester,
    ) async {
      Future<void> open(BuildContext context, TestStore t) =>
          openLegacyVerification(context, t.store);
      await pump(tester, open: open);
      expect(titles(tester), sections["Verification"]);
      expect(find.byType(VerificationPage), findsNothing);

      await tester.pumpWidget(const SizedBox.shrink());
      await pump(tester, size: const Size(900, 820), open: open);
      expect(panes, findsNothing);
      expect(find.byType(VerificationPage), findsOne);
    });
  });

  testWidgets("a subsection's words darken under the pointer, on no tile", (
    tester,
  ) async {
    await pump(tester);
    Color? color() => tester
        .widget<Text>(
          find.descendant(of: navbar, matching: find.text("Password")),
        )
        .style!
        .color;
    final before = color();
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(row("Password")));
    await tester.pumpAndSettle();
    expect(color(), LxPalette.light.foreground);
    expect(
      tester.widget<InkWell>(row("Password")).hoverColor,
      Colors.transparent,
    );
    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle();
    expect(color(), before);
    expect(before, isNot(LxPalette.light.foreground));
  });

  testWidgets("a dialog opened from a card has the page's type, not the "
      "card's", (tester) async {
    await pump(tester);
    final themes = <(ThemeData, ListTileThemeData)>[];
    void note(BuildContext context) =>
        themes.add((Theme.of(context), ListTileTheme.of(context)));
    note(tester.element(panes));
    final card = tester.element(find.byType(ChangePasswordForm));
    note(card);
    expect(themes[1], isNot(themes[0]));
    unawaited(
      showDialog<void>(
        context: card,
        builder: (context) {
          note(context);
          return const Dialog(child: Text("From a card"));
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text("From a card"), findsOne);
    expect(themes.last, themes[0]);
  });

  testWidgets("the model menu has the page's type, not its card's", (
    tester,
  ) async {
    final t = await pump(tester);
    t.apply(
      const ModelsUpdate(
        models: [
          ModelView(
            id: "a",
            name: "Model A",
            default_: true,
            relativeCost: null,
            seesImages: false,
            level: PrivacyLevelView.tee,
          ),
        ],
      ),
    );
    await choose(tester, "Agent");
    (ThemeData, ListTileThemeData) themes(Finder finder) {
      final context = tester.element(finder);
      return (Theme.of(context), ListTileTheme.of(context));
    }

    final page = themes(panes);
    final menu = find.byType(DropdownButton<String>);
    expect(themes(menu), isNot(page));
    await tester.tap(menu);
    await tester.pumpAndSettle();
    expect(themes(find.byType(PickCaption).last), page);
  });

  testWidgets("beside a home's name are its icon, state and action, whatever "
      "is under them, 8 below", (tester) async {
    final t = await pump(tester);
    await choose(tester, "Homes");
    final tile = find.byType(HomeTile).first;
    Finder within(Finder finder) =>
        find.descendant(of: tile, matching: finder).first;
    for (final (state, under, action) in [
      (
        const HaltedHomeState(halt: halt),
        find.text(halt.title),
        find.byIcon(LxIcons.approve),
      ),
      (
        const UnreachableHomeState(
          error: ErrorView(kind: ErrorKind.rateLimited, message: "Busy"),
        ),
        find.text("Busy. Trying again."),
        find.byIcon(LxIcons.approve),
      ),
      (
        const WakingHomeState(step: WakeStep.booting),
        find.byType(LinearProgressIndicator),
        find.byIcon(LxIcons.approve),
      ),
      (
        const NoComputerHomeState(
          deletedAt: 1700000000,
          next: NextComputer.whenUsed,
        ),
        find.textContaining("computer was deleted"),
        find.byType(OutlinedButton),
      ),
    ]) {
      t.apply(HomesUpdate(homes: cloudIn(state)));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      final name = tester.getRect(within(find.text("Cloud")));
      for (final beside in [find.byIcon(LxIcons.cloud), action]) {
        expect(
          tester.getCenter(within(beside)).dy,
          closeTo(name.center.dy, 0.5),
          reason: "$state",
        );
      }
      // A long state goes on under the name's line.
      final waking = find.descendant(
        of: tile,
        matching: find.textContaining("Waking"),
      );
      final above = waking.evaluate().isEmpty
          ? name.bottom
          : tester.getRect(waking).bottom;
      final gap = tester.getRect(within(under)).top - above;
      expect(gap, closeTo(8, 0.5), reason: "$state");
    }
  });

  testWidgets("a home's state is 16 from its button, and its icon 12 from its "
      "name, at a desktop's density too", (tester) async {
    for (final platform in [TargetPlatform.android, TargetPlatform.macOS]) {
      debugDefaultTargetPlatformOverride = platform;
      await pump(tester);
      await choose(tester, "Homes");
      final tile = find.byType(HomeTile).last;
      Rect within(Finder finder) =>
          tester.getRect(find.descendant(of: tile, matching: finder).first);
      final button = within(find.byType(OutlinedButton));
      final icon = within(find.byType(Icon));
      final words = find.descendant(of: tile, matching: find.byType(Text));
      expect(tester.getRect(words.first).left - icon.right, 12);
      expect(button.left - tester.getRect(words.at(1)).right, closeTo(16, 1));
      await tester.pumpWidget(const SizedBox.shrink());
    }
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets("the account number is on its title's line, 20 from Copy", (
    tester,
  ) async {
    await pump(tester);
    final heading = tester.getRect(
      find.descendant(
        of: title("Account number"),
        matching: find.text("Account number"),
      ),
    );
    final number = tester.getRect(find.byType(AccountNumber));
    final copy = tester.getRect(find.byIcon(LxIcons.copy));
    expect(number.center.dy, closeTo(heading.center.dy, 1.5));
    expect(copy.center.dy, closeTo(heading.center.dy, 1.5));
    expect(number.left, greaterThan(heading.right));
    // The number keeps 3 for a caret.
    expect(copy.left - (number.right - 3), closeTo(20, 0.5));
  });

  testWidgets("the layouts change over where the two panes fit", (
    tester,
  ) async {
    await pump(tester, size: const Size(1039, 820));
    expect(find.byTooltip("Sections"), findsOne);
    expect(panes, findsNothing);
    resize(tester, const Size(1040, 820));
    await tester.pumpAndSettle();
    expect(find.byTooltip("Sections"), findsNothing);
    expect(tester.getSize(panes).width, 960);
  });

  testWidgets("by keyboard and to a screen reader, each row is a button, the "
      "chosen section and the subsection in view say so, and the focus stays "
      "in Settings", (tester) async {
    final semantics = tester.ensureSemantics();
    await pump(tester);
    for (final name in rows(tester)) {
      expect(
        tester.getSemantics(row(name).first),
        isSemantics(
          label: name,
          isButton: true,
          isSelected: name == "Account" || name == "Account number",
          hasSelectedState: true,
        ),
      );
    }

    // From a field on the page, whose section goes.
    await tester.tap(find.widgetWithText(OutlinedButton, "Change password"));
    await tester.pumpAndSettle();
    final field = find.descendant(
      of: find.byType(ChangePasswordForm),
      matching: find.byType(EditableText),
    );
    await tester.tap(field.first);
    await tester.pumpAndSettle();
    final typing = tester.widget<EditableText>(field.first).focusNode;
    expect(typing.hasFocus, isTrue);
    await choose(tester, "Homes");
    Finder label(String name) =>
        find.descendant(of: navbar, matching: find.text(name));
    expect(hasFocus(tester, label("Homes")), isTrue);

    // Tab goes on to its first subsection, and Enter goes there.
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    expect(hasFocus(tester, label("Work laptop")), isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(marked(tester), ["Work laptop"]);
    expect(hasFocus(tester, find.byType(HomeTile).last), isTrue);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    semantics.dispose();
  });

  testWidgets("the close button closes", (tester) async {
    await pump(tester);
    await tester.tap(find.byTooltip("Close"));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
  });
}
