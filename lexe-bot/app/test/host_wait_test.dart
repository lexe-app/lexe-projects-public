// A wake that waits for a new host says so in its first step's place, in the
// home's tile, and its bar stops counting steps. The chat's header says it
// wakes, as at every step, and a note over the composer says how long the
// wake takes, and to stay.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatUpdate,
        ChatView,
        ComputerView,
        ErrorKind,
        ErrorView,
        HomeState,
        HomeView,
        HomesUpdate,
        OnlineHomeState,
        ReadySessionView,
        RefusedSyncState,
        RunView,
        SessionUpdate,
        WakeStep,
        WakingHomeState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/widget/chats.dart' show ChatTile, ChatsList;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;

import 'fixtures.dart';
import 'homes_test.dart' show openHome;
import 'settings_fixture.dart' show overviewSettings;

const String note =
    "Waking: starting a new host. This can take about a minute.";

const HomeState booting = WakingHomeState(step: WakeStep.booting);

/// Chat `a`, its turn waiting for its home.
const ChatView queued = ChatView(
  id: "a",
  home: "cloud",
  title: "Look at my notes",
  run: RunView.queued,
  modelQuiet: false,
  pending: false,
  held: true,
  browser: false,
);

/// The homes: the cloud home in `cloud`, and the laptop in `laptop`, or as
/// the fixtures have it.
List<HomeView> homesIn(HomeState cloud, {HomeState? laptop}) => [
  for (final home in cloudIn(cloud))
    home.id == "laptop" && laptop != null
        ? HomeView(
            id: home.id,
            kind: home.kind,
            name: home.name,
            selected: home.selected,
            connections: home.connections,
            connectors: home.connectors,
            connect: home.connect,
            newChat: home.newChat,
            files: home.files,
            memory: home.memory,
            secrets: home.secrets,
            state: laptop,
          )
        : home,
];

/// The app, wide, signed in, with chat `a` open and its turn waiting for
/// the cloud home.
Future<TestStore> pumpQueued(WidgetTester tester) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
  t.openChat([userBlock("1", "Look at my notes")]);
  t.apply(const ChatUpdate(chat: queued));
  await tester.pump();
  return t;
}

Finder tile(String name) =>
    find.ancestor(of: find.text(name), matching: find.byType(HomeTile));

/// `text` in the tile of the home named `name`.
Finder inTile(String name, String text) =>
    find.descendant(of: tile(name), matching: find.text(text));

Finder inHeader(String text) => find.descendant(
  of: find.byType(ChatHeader, skipOffstage: false),
  matching: find.text(text, skipOffstage: false),
  skipOffstage: false,
);

/// The bars of the tile of the home named `name`.
List<LinearProgressIndicator> bars(WidgetTester tester, String name) => tester
    .widgetList<LinearProgressIndicator>(
      find.descendant(
        of: tile(name),
        matching: find.byType(LinearProgressIndicator),
      ),
    )
    .toList();

void main() {
  testWidgets("a wake that waits for a new host says so in its first "
      "step's place", (tester) async {
    final t = await pumpQueued(tester);
    Future<void> wakeAt(WakeStep step) async {
      t.apply(HomesUpdate(homes: cloudIn(WakingHomeState(step: step))));
      await tester.pump();
    }

    const stay = "Keep lexe.bot open until Cloud starts.";
    const usual = "Waking Cloud usually takes under a minute. $stay";
    await openHome(tester, "Cloud");
    await wakeAt(WakeStep.placing);
    expect(inTile("Cloud", "Waking: finding a host"), findsOne);
    expect(inHeader("Waking Cloud"), findsOne);
    expect(bars(tester, "Cloud").single.value, isNotNull);
    // The bar is its one sign of progress.
    final spinner = find.descendant(
      of: tile("Cloud"),
      matching: find.byType(Spinner),
    );
    expect(spinner, findsNothing);
    // Over the composer.
    expect(find.text(usual, skipOffstage: false), findsOne);
    expect(
      tester.getTopLeft(find.text(usual, skipOffstage: false)).dy,
      lessThan(
        tester.getTopLeft(find.byType(Composer, skipOffstage: false)).dy,
      ),
    );

    await wakeAt(WakeStep.booting);
    expect(inTile("Cloud", note), findsOne);
    expect(inHeader("Waking Cloud"), findsOne);
    expect(
      find.text(
        "Starting a new server for Cloud can take about a minute. $stay",
        skipOffstage: false,
      ),
      findsOne,
    );
    // How long a host takes to boot isn't known.
    expect(bars(tester, "Cloud").single.value, isNull);

    await wakeAt(WakeStep.verifying);
    expect(inTile("Cloud", "Waking: verifying the host"), findsOne);
    expect(inHeader("Waking Cloud"), findsOne);
    expect(find.text(usual, skipOffstage: false), findsOne);
    await tester.pump(const Duration(seconds: 1));
    expect(bars(tester, "Cloud").single.value, 2 / 5);

    // While this device can't sync, the header says so, and the note goes.
    const error = ErrorView(kind: ErrorKind.other, message: "Out of step");
    t.apply(syncing(const RefusedSyncState(error: error)));
    await tester.pump();
    expect(inHeader("Not sent"), findsOne);
    expect(find.text(usual, skipOffstage: false), findsNothing);
    t.apply(
      const SessionUpdate(session: ReadySessionView(account: readyAccount)),
    );
    await tester.pump();
    expect(find.text(usual, skipOffstage: false), findsOne);

    // Once the home is up, the note goes.
    t.apply(
      HomesUpdate(
        homes: cloudIn(const OnlineHomeState(computer: ComputerView.ready)),
      ),
    );
    await tester.pump();
    expect(find.text(usual, skipOffstage: false), findsNothing);
  });

  testWidgets("the note is the waking home's alone", (tester) async {
    final t = await pumpQueued(tester);
    const online = OnlineHomeState(computer: ComputerView.ready);
    t.apply(HomesUpdate(homes: homesIn(booting, laptop: online)));
    await openHome(tester, "Cloud");
    expect(inTile("Cloud", note), findsOne);

    // The wake continues while the routes pop.
    Future<void> backTo(String button, Finder destination) async {
      await tester.tap(find.widgetWithText(TextButton, button));
      final clock = tester.binding.clock;
      final deadline = clock.fromNowBy(const Duration(seconds: 5));
      do {
        await tester.pump(const Duration(milliseconds: 16));
      } while (destination.hitTestable().evaluate().isEmpty &&
          clock.now().isBefore(deadline));
      expect(destination.hitTestable(), findsOne);
    }

    await backTo("Settings", find.widgetWithText(TextButton, "Back to chats"));
    await backTo("Back to chats", find.byType(ChatsList));
    await openHome(tester, "Work laptop");
    expect(inTile("Work laptop", "Online"), findsOne);
    expect(bars(tester, "Work laptop"), isEmpty);
  });
}
