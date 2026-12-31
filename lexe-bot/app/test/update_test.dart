// A machine home's update, ready to restart into: in the home list and in
// Settings, and nowhere in a chat; the question while a chat runs there; and
// restarting on the fake, as it goes and as it is refused.

import 'dart:async' show Completer;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        BlocksUpdate,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ComputerView,
        ConnectingHomeState,
        DeletionView,
        ErrorView,
        HomeKind,
        HomeUpdate,
        HomeView,
        HomesUpdate,
        OnlineHomeState,
        Pays,
        RunView,
        Update,
        UpdateLexebotIntent,
        WorkingDeletionState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/homes.dart' show HomeTile, UpdateNotice;

import 'fake.dart';
import 'fixtures.dart';
import 'homes_test.dart' show homeLine, openHome;
import 'settings_fixture.dart' show overviewSettings;

const String release = "0.1.1-8f3c2a91d5e7";
const HomeUpdate ready = HomeUpdate(release: release, restarting: false);

const String detail =
    "lexebot $release is downloaded. Restarting takes a few seconds.";

/// [homes], with the laptop paired and online with `update`, and being
/// removed if `deletion` says so, and new chats going to the home `selected`.
List<HomeView> laptopWith(
  HomeUpdate? update, {
  String selected = "cloud",
  DeletionView? deletion,
}) => [
  for (final home in homes)
    HomeView(
      id: home.id,
      kind: home.kind,
      name: home.name,
      selected: home.id == selected,
      connections: home.connections,
      connectors: home.connectors,
      connect: home.connect,
      newChat: home.newChat,
      files: home.files,
      memory: home.memory,
      secrets: home.secrets,
      state: home.kind == HomeKind.machine
          ? const OnlineHomeState(computer: ComputerView.ready)
          : home.state,
      update: home.kind == HomeKind.machine ? update : null,
      deletion: home.kind == HomeKind.machine ? deletion : null,
    ),
];

/// A chat on the laptop, its run `run`.
ChatSummary laptopChat(RunView run, {String id = "b"}) => ChatSummary(
  id: id,
  home: "laptop",
  title: "Tidy my downloads",
  updatedAt: DateTime(2026, 11, 13, 10).millisecondsSinceEpoch,
  run: run,
  pending: false,
  held: true,
  unread: false,
);

/// The app in a window of `size`, signed in, with the laptop's `update` and
/// `deletion`.
Future<TestStore> pumpApp(
  WidgetTester tester,
  HomeUpdate? update, {
  Size size = const Size(1280, 800),
  DeletionView? deletion,
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  t.apply(HomesUpdate(homes: laptopWith(update, deletion: deletion)));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

/// `finder`, within the laptop's tile in Settings.
Finder inTile(Finder finder) => find.descendant(
  of: find.widgetWithText(HomeTile, "Work laptop"),
  matching: finder,
);

void main() {
  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("the laptop's line says it is ready, and no more ($window)", (
      tester,
    ) async {
      await pumpApp(tester, ready, size: size);
      expect(
        find.descendant(
          of: homeLine("Work laptop"),
          matching: find.text("Update ready"),
        ),
        findsOne,
      );
      expect(find.text("Restart to update"), findsNothing);
      expect(find.text(detail), findsNothing);
      // The cloud home, with none, says nothing.
      expect(find.text("Update ready"), findsOne);
    });
  }

  testWidgets("a home being removed has nothing to do but wait", (
    tester,
  ) async {
    const working = DeletionView(
      warning: "Gone for good",
      state: WorkingDeletionState(),
    );
    await pumpApp(tester, ready, deletion: working);
    await openHome(tester, "Work laptop");
    expect(inTile(find.text("Removing")), findsOne);
    expect(find.text("Update ready"), findsNothing);
    expect(find.text("Restart to update"), findsNothing);
  });

  testWidgets("Settings says what it is and what restarting does", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(800, 3000) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: laptopWith(ready)));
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

    final lines = ["Update ready", detail, "Restart to update"];
    for (final line in lines) {
      expect(inTile(find.text(line)), findsOne);
    }
    // In that order, and no more.
    final tops = [
      for (final line in lines) tester.getTopLeft(inTile(find.text(line))).dy,
    ];
    expect(tops, [...tops]..sort());
    final texts = find.descendant(
      of: find.byType(UpdateNotice),
      matching: find.byType(Text),
    );
    expect(texts, findsExactly(lines.length));

    await tester.tap(inTile(find.text("Restart to update")));
    await tester.pump();
    expect(t.dispatched.last, const UpdateLexebotIntent(home: "laptop"));
  });

  testWidgets("restarts at once while no chat of it runs", (tester) async {
    final t = await pumpApp(tester, ready);
    t.apply(
      ChatsUpdate(
        chats: [
          // Running, but on the cloud home.
          ChatSummary(
            id: "a",
            home: "cloud",
            title: "Look at my notes",
            updatedAt: DateTime(2026, 11, 13, 9).millisecondsSinceEpoch,
            run: RunView.thinking,
            pending: false,
            held: true,
            unread: false,
          ),
          // On the laptop, but waiting to start, or done.
          for (final run in [RunView.queued, RunView.waking, RunView.idle])
            laptopChat(run, id: run.name),
        ],
      ),
    );
    await openHome(tester, "Work laptop");

    await tester.tap(inTile(find.text("Restart to update")));
    await settle(tester);
    expect(find.byType(AlertDialog), findsNothing);
    expect(t.dispatched.last, const UpdateLexebotIntent(home: "laptop"));
  });

  for (final run in [RunView.thinking, RunView.tool, RunView.waitingApproval]) {
    testWidgets("asks first while a chat of it runs (${run.name})", (
      tester,
    ) async {
      final t = await pumpApp(tester, ready);
      t.apply(ChatsUpdate(chats: [laptopChat(run)]));
      await openHome(tester, "Work laptop");
      Future<void> ask() async {
        await tester.tap(inTile(find.text("Restart to update")));
        await settle(tester);
        final dialog = find.byType(AlertDialog);
        for (final text in [
          "Restart to update?",
          "A chat is running on this computer. Restarting stops the chat.",
        ]) {
          expect(
            find.descendant(of: dialog, matching: find.text(text)),
            findsOne,
          );
        }
      }

      await ask();
      await tester.tap(find.text("Cancel"));
      await settle(tester);
      expect(find.byType(AlertDialog), findsNothing);
      expect(t.dispatched.whereType<UpdateLexebotIntent>(), isEmpty);

      await ask();
      await tester.tap(find.widgetWithText(FilledButton, "Restart"));
      await settle(tester);
      expect(t.dispatched.last, const UpdateLexebotIntent(home: "laptop"));
    });
  }

  testWidgets("restarting, its button says so with a spinner, and can't be "
      "pressed again", (tester) async {
    final t = await pumpApp(
      tester,
      const HomeUpdate(release: release, restarting: true),
    );
    await openHome(tester, "Work laptop");
    expect(inTile(find.text("Restart to update")), findsNothing);
    final button = find.widgetWithText(OutlinedButton, "Restarting");
    expect(inTile(button), findsOne);
    expect(
      find.descendant(of: button, matching: find.byType(Spinner)),
      findsOne,
    );
    expect(tester.widget<OutlinedButton>(inTile(button)).onPressed, isNull);
    await tester.tap(inTile(button));
    await tester.pump();
    expect(t.dispatched.whereType<UpdateLexebotIntent>(), isEmpty);
  });

  testWidgets("a chat on it says nothing of it", (tester) async {
    final t = await pumpApp(tester, ready);
    Finder inPane(Finder finder) =>
        find.descendant(of: find.byType(ChatPane), matching: finder);
    void expectQuiet() {
      for (final text in ["Update ready", "Restart to update", detail]) {
        expect(inPane(find.text(text)), findsNothing);
      }
    }

    // A new chat on it, then one with messages.
    t.apply(HomesUpdate(homes: laptopWith(ready, selected: "laptop")));
    await tester.pump();
    expectQuiet();
    const chat = ChatView(
      id: "b",
      home: "laptop",
      title: "Tidy my downloads",
      run: RunView.idle,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );
    t.apply(ChatsUpdate(chats: [laptopChat(RunView.idle)]));
    t.apply(const ChatUpdate(chat: chat));
    final blocks = [userBlock("1", "Tidy my downloads")];
    t.apply(BlocksUpdate(chat: "b", keys: const ["1"], blocks: blocks));
    await tester.pump();
    expect(inPane(find.text("Tidy my downloads")), findsWidgets);
    expectQuiet();
  });

  group("on the fake", () {
    /// The app over the fake `start` creates, once the laptop has its update.
    Future<ClientStore> pumpFake(
      WidgetTester tester,
      ClientStore Function() start,
    ) async {
      final store = (await tester.runAsync(() async {
        final store = start();
        await until(() => laptop(store)?.update != null);
        return store;
      }))!;
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(LexeBotApp(store: store));
      await untilShown(tester, homeLine("Work laptop"));
      await openHome(tester, "Work laptop");
      await untilShown(tester, inTile(find.text("Restart to update")));
      return store;
    }

    testWidgets("restarts, connects, and comes back with no update", (
      tester,
    ) async {
      late final Completer<void> restarting;
      late final Completer<bool> renderedRestart;
      final store = await pumpFake(tester, () {
        restarting = Completer<void>();
        renderedRestart = Completer<bool>();
        return startUpdateFake(renderedRestart);
      });
      // It connects for only a moment, so the store says when.
      var connected = false;
      void follow() {
        final home = laptop(store);
        if (home?.update?.restarting == true && !restarting.isCompleted) {
          restarting.complete();
        }
        connected |=
            restarting.isCompleted && home?.state is ConnectingHomeState;
      }

      store.homes.addListener(follow);
      addTearDown(() => store.homes.removeListener(follow));

      final restart = inTile(find.text("Restart to update")).hitTestable();
      expect(restart, findsOne);
      await tester.tap(restart);
      await tester.runAsync(
        () => restarting.future.timeout(
          const Duration(seconds: 10),
          onTimeout: () => fail("The store did not see the laptop restarting"),
        ),
      );
      expect(laptop(store)?.update?.restarting, isTrue);
      await tester.pump();
      expect(inTile(find.text("Restarting")), findsOne);

      await tester.runAsync(() async {
        renderedRestart.complete(true);
        await until(() => connected && laptop(store)!.state is OnlineHomeState);
      });
      await tester.pump();
      expect(laptop(store)!.update, isNull);
      expect(inTile(find.text("Online")), findsOne);
      expect(find.text("Update ready"), findsNothing);
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets("refused, says why, and the button comes back", (tester) async {
      final store = await pumpFake(tester, () => startFake("update_refused"));
      final errors = <ErrorView>[];
      final listening = store.errors.listen(errors.add);
      addTearDown(listening.cancel);

      await tester.tap(inTile(find.text("Restart to update")));
      await untilShown(tester, inTile(find.text("Restarting")));
      await untilShown(tester, find.byType(SnackBar));
      expect(
        find.descendant(
          of: find.byType(SnackBar),
          matching: find.text(errors.single.message),
        ),
        findsWidgets,
      );
      expect(errors.single.message, contains(release));
      await untilShown(tester, inTile(find.text("Restart to update")));
      expect(laptop(store)!.state, isA<OnlineHomeState>());
    });
  });
}

/// Lets Flutter draw the real restarting update before it sees later views.
ClientStore startUpdateFake(Completer<bool> renderedRestart) {
  final client = AppClient.fake(scenario: "update_ready", pays: Pays.here);
  List<Update>? afterRestarting;
  final store = ClientStore(
    dispatch: (intent) => client.dispatch(intent: intent),
    nextUpdates: () async {
      if (afterRestarting case final rest?) {
        afterRestarting = null;
        if (!await renderedRestart.future) return const [];
        if (rest.isNotEmpty) return rest;
      }

      final batch = await client.nextUpdates();
      if (renderedRestart.isCompleted) return batch;
      final restarting = batch.indexWhere(
        (update) =>
            update is HomesUpdate &&
            update.homes.any(
              (home) =>
                  home.name == "Work laptop" && home.update?.restarting == true,
            ),
      );
      if (restarting < 0) return batch;

      // Rust can return the next home state in the same batch.
      final end = restarting + 1;
      afterRestarting = batch.sublist(end);
      return batch.sublist(0, end);
    },
    onClose: () {
      if (!renderedRestart.isCompleted) renderedRestart.complete(false);
      client.close();
      client.dispose();
    },
  );
  addTearDown(store.close);
  return store;
}

/// Draws for a second: long enough for a dialog to open or close, where a
/// running chat's spinner never lets the frames settle.
Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
}

/// The store's machine home, once read.
HomeView? laptop(ClientStore store) => store.homes.value
    .where((home) => home.kind == HomeKind.machine)
    .firstOrNull;
