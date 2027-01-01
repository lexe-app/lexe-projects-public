// A home's line and tile, and removing a machine home on the fake.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ComputerView,
        CreditsView,
        DeleteHomeIntent,
        DeletionView,
        ErrorKind,
        ErrorView,
        FailedDeletionState,
        FailedHomeState,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeState,
        HomeUpdate,
        HomeView,
        MemoryView,
        MethodsView,
        NeedsCodePairingState,
        NextComputer,
        NoComputerHomeState,
        OfflineHomeState,
        OnlineHomeState,
        PlainNewChatView,
        PrivacyLevelView,
        UnpairedHomeState,
        UnreachableHomeState,
        WhyOut,
        WorkingDeletionState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/chats.dart' show ChatsList;
import 'package:lexe_bot/widget/homes.dart'
    show
        HomeDot,
        HomeLine,
        HomeTile,
        confirmsName,
        homeAsks,
        homeStatus,
        newChatLead,
        offeredWake,
        removing;

import 'credit_views.dart' show standingSummary;
import 'fake.dart';
import 'fixtures.dart' show TestStore, cloudIn, homeAt;
import 'plan_screen_test.dart' show out;

/// Home `name`'s line in the chats list.
Finder homeLine(String name) => find.widgetWithText(HomeLine, name);

/// Scrolls the chats list to home `name`'s line, as the list builds only
/// the lines near its view.
Future<void> showHomeLine(WidgetTester tester, String name) async {
  await tester.scrollUntilVisible(
    homeLine(name),
    200,
    scrollable: find
        .descendant(
          of: find.byType(ChatsList),
          matching: find.byType(Scrollable),
        )
        .first,
  );
  // The final ensureVisible can change the scroll offset between frames.
  await tester.pump();
}

/// Opens Settings at home `name`, by its line in the chats list, past the
/// page's way in and its scroll to the home's tile.
Future<void> openHome(WidgetTester tester, String name) async {
  await showHomeLine(tester, name);
  final line = homeLine(name);
  expect(line.hitTestable(), findsOne);
  await tester.tap(line);
  // Each of the page's way in and the scroll starts its clock on the frame
  // after it starts, so each takes a frame more than its time.
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  await tester.pump(const Duration(seconds: 1));
}

void main() {
  test("a home's line says only what the home asks of the person", () {
    const p = LxPalette.light;
    final credits = (TestStore()..signIn()).store.readCredit;
    HomeView home(HomeState state, {HomeUpdate? update}) => HomeView(
      id: "h",
      kind: HomeKind.cloud,
      name: "Cloud",
      selected: false,
      connections: const [],
      connectors: const [],
      connect: const HomeConnectView(),
      newChat: const PlainNewChatView(suggestions: []),
      files: const HomeFilesView(changesFiles: false, hasTrash: false),
      memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
      secrets: const HomeSecretsView(kept: [], setsUses: false),
      state: state,
      update: update,
    );
    const online = OnlineHomeState(computer: ComputerView.ready);
    const error = ErrorView(kind: ErrorKind.network, message: "Broke.");

    // Its common states, and one the client mends by itself, ask nothing.
    for (final state in [
      online,
      const AsleepHomeState(),
      const UnreachableHomeState(error: error),
    ]) {
      expect(homeAsks(home(state), credits, p), isNull, reason: "$state");
    }

    expect(homeAsks(home(const FailedHomeState(error: error)), credits, p), (
      "Broke.",
      p.error,
    ));
    const unpaired = UnpairedHomeState(pairing: NeedsCodePairingState());
    expect(homeAsks(home(unpaired), credits, p), ("Not paired", p.fgSecondary));
    expect(homeAsks(home(const AsleepHomeState()), out(WhyOut.noPlan), p), (
      "No plan",
      p.error,
    ));
    const update = HomeUpdate(release: "0.1.1", restarting: false);
    expect(homeAsks(home(online, update: update), credits, p), (
      "Update ready",
      p.fgSecondary,
    ));
  });

  testWidgets("a home whose computer is starting reads as on its way", (
    tester,
  ) async {
    const p = LxPalette.light;
    final credits = (TestStore()..signIn()).store.readCredit;
    Future<(String, Color?)> shown(ComputerView computer) async {
      final home = cloudIn(OnlineHomeState(computer: computer)).first;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: HomeDot(state: home.state),
        ),
      );
      final dot = find.descendant(
        of: find.byType(HomeDot),
        matching: find.byType(Container),
      );
      if (dot.evaluate().isEmpty) return (homeStatus(home, credits), null);
      final box = tester.widget<Container>(dot);
      return (
        homeStatus(home, credits),
        (box.decoration! as BoxDecoration).color,
      );
    }

    // A home that works has no dot.
    expect(await shown(ComputerView.ready), ("Online", null));
    expect(await shown(ComputerView.starting), ("Starting", p.fgSecondary));
    expect((await shown(ComputerView.failed)).$2, p.error);
  });

  testWidgets("offers each home's action by its state", (tester) async {
    final credits = (TestStore()..signIn()).store.readCredit;
    HomeView home(HomeState state, {DeletionView? deletion}) => HomeView(
      id: "h",
      kind: HomeKind.cloud,
      name: "Cloud",
      selected: false,
      connections: const [],
      connectors: const [],
      connect: const HomeConnectView(),
      newChat: const PlainNewChatView(suggestions: []),
      files: const HomeFilesView(changesFiles: false, hasTrash: false),
      memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
      secrets: const HomeSecretsView(kept: [], setsUses: false),
      state: state,
      deletion: deletion,
    );
    FailedHomeState failed(ErrorKind kind) => FailedHomeState(
      error: ErrorView(kind: kind, message: "Refused"),
    );

    /// The labels of the tile's buttons for `home`.
    Future<List<String>> actions(HomeView home) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: HomeTile(
              home: home,
              credits: credits,
              dispatch: (_) {},
              onPair: () {},
              onCredits: () {},
              onUpdate: () {},
            ),
          ),
        ),
      );
      return find
          .descendant(
            of: find.byType(OutlinedButton),
            matching: find.byType(Text),
          )
          .evaluate()
          .map((element) => (element.widget as Text).data!)
          .toList();
    }

    expect(await actions(home(const AsleepHomeState())), ["Wake now"]);
    expect(await actions(home(failed(ErrorKind.other))), ["Try again"]);
    expect(await actions(home(failed(ErrorKind.noCredit))), [
      "See your credit",
    ]);

    // Credit may refuse a wake, so none is offered until it is read, nor
    // while the account is out of it.
    final read = credits!;
    final out = CreditsView(
      balanceMicro: 0,
      balance: "0 credits",
      spendable: "0 credits",
      worth: read.worth,
      outOfCredit: true,
      whyOut: WhyOut.usedUp,
      summary: standingSummary(WhyOut.usedUp),
      plan: read.plan,
      can: read.can,
      offer: read.offer,
      methods: MethodsView(wallets: []),
    );
    const deleted = NoComputerHomeState(
      deletedAt: 1_700_000_000,
      next: NextComputer.whenUsed,
    );
    for (final state in [failed(ErrorKind.other), deleted]) {
      expect(offeredWake(home(state), read), isNotNull);
      expect(offeredWake(home(state), null), isNull);
      expect(offeredWake(home(state), out), isNull);
    }
    expect(await actions(home(const OfflineHomeState())), isEmpty);
    const working = DeletionView(
      warning: "Gone for good",
      state: WorkingDeletionState(),
    );
    expect(
      await actions(home(const AsleepHomeState(), deletion: working)),
      isEmpty,
    );
  });

  /// The fake in `scenario`, once it has read the cloud home and the laptop.
  Future<ClientStore> start(String scenario) async {
    final store = startFake(scenario);
    await until(() => store.homes.value.length == 2);
    return store;
  }

  HomeView? laptop(ClientStore store) => store.homes.value
      .where((home) => home.kind == HomeKind.machine)
      .firstOrNull;

  /// Every status the laptop shows, in order, as `store` removes it, until
  /// `done` holds.
  Future<List<String?>> remove(
    ClientStore store,
    bool Function(HomeView? laptop) done,
  ) async {
    final shown = <String?>[];
    void show() {
      final status = switch (laptop(store)) {
        final home? => homeStatus(home, store.readCredit),
        null => null,
      };
      if (shown.isEmpty || shown.last != status) shown.add(status);
    }

    store.homes.addListener(show);
    store.dispatch(
      DeleteHomeIntent(home: laptop(store)!.id, name: "Work laptop"),
    );
    await until(() => done(laptop(store)));
    store.homes.removeListener(show);
    return shown;
  }

  bool failed(HomeView? laptop) =>
      laptop?.deletion?.state is FailedDeletionState;

  test("a new chat's lead says only the person reads it, unless its home's "
      "way to the models is known and open", () {
    const own = "Ask about anything. Only you can read your chats and files.";
    expect(newChatLead(homeAt(HomeKind.cloud, PrivacyLevelView.tee)), own);
    expect(newChatLead(homeAt(HomeKind.cloud, null)), own);
    expect(newChatLead(null), own);
    for (final level in [PrivacyLevelView.unchecked, PrivacyLevelView.zdr]) {
      expect(newChatLead(homeAt(HomeKind.cloud, level)), "Ask about anything.");
    }
  });

  test("offers to remove a machine home, not the cloud home", () async {
    final store = await start("signed_in");
    final cloud = store.homes.value.firstWhere(
      (home) => home.kind == HomeKind.cloud,
    );
    expect(cloud.deletion, isNull);
    final home = laptop(store)!;
    expect(home.deletion!.warning, isNotEmpty);
    expect(home.deletion!.state, isNull);
    expect(confirmsName("Work laptp", home), isFalse);
    expect(confirmsName(" Work laptop ", home), isTrue);
  });

  test("removes a machine home, which then leaves the list", () async {
    final store = await start("signed_in");
    final shown = await remove(store, (laptop) => laptop == null);
    expect(shown, ["Removing", null]);
  });

  test("says why a removal failed, and tries again", () async {
    final store = await start("delete_fails");
    final shown = await remove(store, failed);
    expect(shown, ["Removing", "Not paired"]);
    final state = laptop(store)!.deletion!.state! as FailedDeletionState;
    expect(state.error.message, isNotEmpty);
    expect(removing(laptop(store)!), isFalse);

    // Asking again tries again.
    final again = await remove(store, (laptop) => removing(laptop!));
    expect(again, ["Removing"]);
    await until(() => failed(laptop(store)));
  });
}
