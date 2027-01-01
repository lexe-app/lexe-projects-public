// The Debug page, which five taps on Settings' version line open, and its
// entries, which show the opening again on a new chat.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ChatUpdate,
        ChatView,
        CreditsUpdate,
        DailyCreditsRefill,
        FreeView,
        HaltedHomeState,
        HomeKind,
        HomesUpdate,
        LiveSyncState,
        OpenChatIntent,
        OutCreditsStanding,
        RoutinesUpdate,
        RunView,
        ShowOpeningIntent,
        ViewingIntent,
        WaitingNewChatView,
        WaitingView,
        WhyOut;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/debug.dart' show DebugPage;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'credit_views.dart' show creditsView, standingSummary;
import 'credits_simple_test.dart' show creditSummary;
import 'fake.dart' show startFake, untilShown;
import 'fixtures.dart'
    show TestStore, cloudIn, halt, homeAt, homes, syncing, userBlock;
import 'memory_call_test.dart' show call, link;
import 'routines_test.dart' show routine;
import 'settings_fixture.dart' show overviewSettings;
import 'welcome_test.dart' show opening, openingIn;

/// Settings on a phone, read, over a page that records each chat that
/// Settings open: null for a new one.
Future<(TestStore, List<String?>)> pumpSettings(WidgetTester tester) async {
  tester.view.physicalSize =
      const Size(390, 844) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(overviewSettings());
  final opened = <String?>[];
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => openSettings(context, t.store, onChat: opened.add),
            child: const Text("Open settings"),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open settings"));
  await tester.pumpAndSettle();
  return (t, opened);
}

/// Taps Settings' version line `times` times.
Future<void> tapVersion(WidgetTester tester, int times) async {
  // A chat's memory link opens a detail over the page with the version.
  if (find.widgetWithText(TextButton, "Settings").evaluate().isNotEmpty) {
    await tester.tap(find.widgetWithText(TextButton, "Settings"));
    await tester.pumpAndSettle();
  }
  final line = find.text("lexe.bot 0.1.2");
  await tester.ensureVisible(line);
  await tester.pumpAndSettle();
  for (var i = 0; i < times; i++) {
    await tester.tap(line);
  }
  await tester.pumpAndSettle();
}

const ordinary = "Show the first chat again";
const free = "Show it as a free account";

void main() {
  testWidgets("five taps on Settings' version line open the Debug page, and "
      "four don't", (tester) async {
    await pumpSettings(tester);
    await tapVersion(tester, 1);
    await tester.pump(const Duration(seconds: 3));
    await tapVersion(tester, 4);
    expect(find.byType(DebugPage), findsNothing);
    await tapVersion(tester, 1);
    expect(find.byType(DebugPage), findsOne);
    expect(find.textContaining("real account and connections"), findsOne);
    expect(find.textContaining("won't start an inbox review"), findsOne);
  });

  testWidgets("neither replay starts while the account or home blocks it", (
    tester,
  ) async {
    final (t, opened) = await pumpSettings(tester);
    await tapVersion(tester, 5);
    t.dispatched.clear();
    const tier = FreeView(
      line: "Free",
      offersPlan: false,
      routines: "",
      routineWait: "",
    );

    Future<void> check(String? reason) async {
      await tester.pump();
      if (reason != null) expect(find.text(reason), findsOne);
      for (final label in [ordinary, free]) {
        final tile = find.widgetWithText(ListTile, label);
        expect(tester.widget<ListTile>(tile).enabled, reason == null);
        if (reason != null) await tester.tap(tile);
      }
      expect(t.dispatched, isEmpty);
      expect(opened, isEmpty);
      expect(find.byType(DebugPage), findsOne);
    }

    const waiting = "Waiting for your account…";
    t.store.credits.value = null;
    await check(waiting);
    t.apply(
      CreditsUpdate(
        credits: creditsView(null, free: tier, summary: standingSummary(null)),
      ),
    );
    await check(null);
    t.apply(syncing(const LiveSyncState(), firstSync: true));
    await check(waiting);
    t.apply(syncing(const LiveSyncState()));
    t.apply(const HomesUpdate(homes: []));
    await check(waiting);
    t.apply(HomesUpdate(homes: openingIn(newChat: const WaitingNewChatView())));
    await check(waiting);
    t.apply(HomesUpdate(homes: cloudIn(const HaltedHomeState(halt: halt))));
    await check(halt.title);
    t.apply(const HomesUpdate(homes: homes));
    for (final (why, words) in [
      (WhyOut.lapsed, "Out: lapsed."),
      (WhyOut.daySpent, "Out of credits. Today's credits are used up."),
      (WhyOut.door, "Out: door."),
      (WhyOut.signIn, "Your free credits were paused while you were away."),
      (WhyOut.belowZero, "Your balance is below zero."),
      (WhyOut.computerSpent, "Your cloud computer is out of credits."),
    ]) {
      final credits = creditsView(
        why,
        free: why == WhyOut.lapsed ? null : tier,
        summary: standingSummary(why),
      );
      t.apply(CreditsUpdate(credits: credits));
      await check(words);
    }
    t.apply(
      HomesUpdate(homes: [homeAt(HomeKind.machine, null, selected: true)]),
    );
    await check(null);
    t.apply(
      CreditsUpdate(
        credits: creditsView(
          WhyOut.belowZero,
          summary: standingSummary(WhyOut.belowZero),
        ),
      ),
    );
    await check(null);
  });

  testWidgets("the email gate gives both ways to go on", (tester) async {
    final store = startFake("free_door");
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: DebugPage(store: store, onNewChat: () {}),
      ),
    );
    await untilShown(
      tester,
      find.text(
        "Add an email address in Settings to get 100 free credits each day, "
        "or start the plan to go on.",
      ),
    );
    for (final label in [ordinary, free]) {
      final tile = tester.widget<ListTile>(
        find.widgetWithText(ListTile, label),
      );
      expect(tile.enabled, isFalse);
    }
  });

  testWidgets("spent Free credits say when they return in local time", (
    tester,
  ) async {
    final (t, _) = await pumpSettings(tester);
    final summary = creditSummary(
      left: 0,
      standing: const OutCreditsStanding(why: WhyOut.daySpent),
      refill: DailyCreditsRefill(
        credits: 100,
        at: DateTime(2026, 12, 23, 16, 5).millisecondsSinceEpoch ~/ 1000,
      ),
    );
    t.apply(
      CreditsUpdate(credits: creditsView(WhyOut.daySpent, summary: summary)),
    );
    await tapVersion(tester, 5);
    expect(
      find.textContaining(RegExp(r"^Out of credits\. More .*4:05 PM\.$")),
      findsOne,
    );
    expect(
      tester.widget<ListTile>(find.widgetWithText(ListTile, free)).enabled,
      isFalse,
    );
  });

  testWidgets("the version and last choice clear the phone navigation bar", (
    tester,
  ) async {
    final view = tester.view;
    final ratio = view.devicePixelRatio;
    view.padding = view.viewPadding = FakeViewPadding(bottom: 48 * ratio);
    addTearDown(view.resetPadding);
    addTearDown(view.resetViewPadding);
    final (_, opened) = await pumpSettings(tester);
    final version = find.text("lexe.bot 0.1.2");
    await tester.ensureVisible(version);
    await tester.pumpAndSettle();
    expect(tester.getBottomLeft(version).dy, lessThanOrEqualTo(844 - 48));
    await tapVersion(tester, 5);
    view.physicalSize = const Size(390, 260) * ratio;
    await tester.pumpAndSettle();
    final last = find.widgetWithText(ListTile, free);
    await tester.scrollUntilVisible(
      last,
      80,
      scrollable: find.descendant(
        of: find.byType(DebugPage),
        matching: find.byType(Scrollable),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.getBottomLeft(last).dy, lessThanOrEqualTo(260 - 48));
    await tester.tap(last);
    await tester.pumpAndSettle();
    expect(opened, [null]);
  });

  const phone = Size(390, 844);
  const wide = Size(1280, 820);
  final viewing = <String?>[];

  Future<TestStore> fromHome(
    WidgetTester tester,
    String? tool,
    String? entry,
    Size from,
  ) async {
    tester.view.physicalSize = from * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()
      ..signIn()
      ..apply(overviewSettings());
    viewing.clear();
    t.onDispatch = (intent) {
      if (intent is ViewingIntent) viewing.add(intent.chat);
    };
    await tester.pumpWidget(LexeBotApp(store: t.store));
    await tester.pumpAndSettle();
    if (tool == null) {
      await tester.tap(find.byTooltip("Settings"));
    } else {
      await tester.tap(find.text("Look at my notes"));
      t.openChat([
        userBlock("u", "Remember I like tea"),
        Block(key: "c", at: 3, content: call(tool)),
      ]);
      await tester.pumpAndSettle();
      expect(viewing.last, "a");
      if (entry == null) return t;
      await tester.tap(find.text("1 step"));
      await tester.pumpAndSettle();
      await tester.tap(find.text(entry));
    }
    await tester.pumpAndSettle();
    t.dispatched.clear();
    return t;
  }

  Future<void> backToList(WidgetTester tester, TestStore t) async {
    t.dispatched.clear();
    await tester.tap(find.byTooltip("Chats"));
    await tester.pumpAndSettle();
    expect(t.dispatched.whereType<OpenChatIntent>(), [const OpenChatIntent()]);
    expect(find.byTooltip("Chats"), findsNothing);
    expect(find.byTooltip("Settings"), findsOne);
    expect(viewing.last, isNull);
  }

  testWidgets("widening leaves the visible chat marked as viewed", (
    tester,
  ) async {
    await fromHome(tester, "remember", null, phone);
    tester.view.physicalSize = wide * tester.view.devicePixelRatio;
    await tester.pumpAndSettle();
    expect(find.byTooltip("Chats"), findsNothing);
    expect(viewing.last, "a", reason: "Viewing updates: $viewing");
  });

  for (final blocked in [false, true]) {
    testWidgets("widening keeps the current chat after Settings closes "
        "(blocked Debug: $blocked)", (tester) async {
      final t = await fromHome(tester, "remember", link, phone);
      if (blocked) {
        t.apply(
          CreditsUpdate(
            credits: creditsView(
              WhyOut.lapsed,
              summary: standingSummary(WhyOut.lapsed),
            ),
          ),
        );
        await tapVersion(tester, 5);
      }
      tester.view.physicalSize = wide * tester.view.devicePixelRatio;
      await tester.pumpAndSettle();
      if (blocked) {
        await tester.tap(find.text(free));
        expect(t.dispatched.whereType<ShowOpeningIntent>(), isEmpty);
        await tester.tap(find.byTooltip("Close"));
        await tester.pumpAndSettle();
      } else {
        await tester.tap(find.widgetWithText(TextButton, "Settings"));
        await tester.pumpAndSettle();
      }
      expect(find.text("Back to chats"), findsOne);
      await tester.tap(find.text("Back to chats"));
      await tester.pumpAndSettle();
      expect(t.dispatched.whereType<OpenChatIntent>(), isEmpty);
      expect(find.byTooltip("Chats"), findsNothing);
      expect(find.text("Remember I like tea", findRichText: true), findsOne);
      expect(viewing.last, "a", reason: "Viewing updates: $viewing");
    });
  }

  testWidgets("a waiting run from About opens one phone chat", (tester) async {
    final t = await fromHome(tester, "set_about_user", "About you", phone);
    t.apply(
      RoutinesUpdate(
        routines: [
          routine(waiting: const WaitingView(chat: "b", since: 1700000000000)),
        ],
      ),
    );
    final routines = find.text("Routines");
    await tester.ensureVisible(routines);
    await tester.pumpAndSettle();
    await tester.tap(routines);
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining("Waiting for you since"));
    expect(
      t.dispatched.whereType<OpenChatIntent>().last,
      const OpenChatIntent(chat: "b"),
    );
    t.apply(
      const ChatUpdate(
        chat: ChatView(
          id: "b",
          home: "cloud",
          title: "Water the plants",
          run: RunView.waitingApproval,
          modelQuiet: false,
          pending: false,
          held: true,
          browser: false,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text("Water the plants"), findsOne);
    expect(viewing.last, "b", reason: "Viewing updates: $viewing");
    await backToList(tester, t);
  });

  testWidgets("a phone chat survives widening and narrowing under Debug", (
    tester,
  ) async {
    final t = await fromHome(tester, "remember", link, phone);
    await tapVersion(tester, 5);
    for (final size in [wide, phone]) {
      tester.view.physicalSize = size * tester.view.devicePixelRatio;
      await tester.pumpAndSettle();
      expect(find.byType(DebugPage), findsOne);
    }
    await tester.tap(find.text(free));
    expect(t.dispatched.whereType<ShowOpeningIntent>(), [
      const ShowOpeningIntent(free: true),
    ]);
    t.apply(const ChatUpdate(chat: null));
    t.apply(HomesUpdate(homes: openingIn()));
    await tester.pumpAndSettle();
    expect(find.textContaining(opening.greeting), findsOne);
    await backToList(tester, t);
  });

  for (final (tool, entry, from, to) in [
    ("remember", link, phone, phone),
    ("set_about_user", "About you", phone, phone),
    (null, "Settings", phone, phone),
    (null, "Settings", wide, phone),
    (null, "Settings", phone, wide),
    ("remember", link, phone, wide),
    ("set_about_user", "About you", wide, phone),
  ]) {
    testWidgets("replay from $entry keeps the new chat visible "
        "(${from.width} to ${to.width})", (tester) async {
      final t = await fromHome(tester, tool, entry, from);
      await tapVersion(tester, 5);
      if (from != to) {
        tester.view.physicalSize = to * tester.view.devicePixelRatio;
        await tester.pumpAndSettle();
        expect(find.byType(DebugPage), findsOne);
      }
      await tester.tap(find.text(ordinary));
      expect(t.dispatched, contains(const ShowOpeningIntent(free: false)));
      expect(t.dispatched.last, const OpenChatIntent());
      t.apply(const ChatUpdate(chat: null));
      t.apply(HomesUpdate(homes: openingIn()));
      await tester.pumpAndSettle();
      expect(find.textContaining(opening.greeting), findsOneWidget);
      expect(find.byTooltip("Chats"), to == phone ? findsOne : findsNothing);
      expect(find.text("Back to chats"), findsNothing);
    });
  }

  for (final (entry, asFree) in [(ordinary, false), (free, true)]) {
    testWidgets("'$entry' shows the opening again on a new chat", (
      tester,
    ) async {
      final (t, opened) = await pumpSettings(tester);
      await tapVersion(tester, 5);
      await tester.tap(find.text(entry));
      await tester.pumpAndSettle();
      expect(t.dispatched.last, ShowOpeningIntent(free: asFree));
      expect(opened, [null]);
      expect(find.byType(DebugPage), findsNothing);
      expect(find.text("Back to chats"), findsNothing);
    });
  }
}
