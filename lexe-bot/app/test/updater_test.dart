// The Mac app's updates: the page of an update that is ready, which waits
// for a minute without input and for a running turn, the must-update page
// that updates the app, or on Windows opens the Microsoft Store, and
// Sparkle's updater over its channel.

import 'dart:io' show Directory, File;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatSummary,
        ChatsUpdate,
        FileSaveState,
        HomeFilesView,
        HomesUpdate,
        LockedSessionView,
        RunView,
        SavingFileSaveState,
        SendIntent,
        SessionUpdate,
        SignedOutSessionView,
        UpdateRequiredSessionView;
import 'package:flutter/foundation.dart'
    show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show LogicalKeyboardKey, MethodCall, MethodChannel, StandardMethodCodec;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp, UpdateGate;
import 'package:lexe_bot/file_edit.dart' show FileEdit, FileEditHost;
import 'package:lexe_bot/route/home.dart' show HomeShell;
import 'package:lexe_bot/route/signed_out.dart'
    show UpdateReadyPage, UpdateRequiredPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/updater.dart'
    show
        FakeUpdater,
        SparkleUpdater,
        UpToDate,
        UpdateDownloading,
        UpdateFailed,
        UpdateReady,
        Updater;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fixtures.dart';

/// The app signed in, with `updater`.
Future<TestStore> pumpApp(WidgetTester tester, Updater? updater) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  await tester.pumpWidget(LexeBotApp(store: t.store, updater: updater));
  await tester.pump();
  return t;
}

/// The signed-in chat, its turn at `run`.
ChatsUpdate chatAt(RunView run) => ChatsUpdate(
  chats: [
    ChatSummary(
      id: "a",
      home: "cloud",
      title: "Look at my notes",
      updatedAt: DateTime(2026, 11, 13, 9).millisecondsSinceEpoch,
      run: run,
      pending: false,
      held: true,
      unread: false,
    ),
  ],
);

/// An edit of a file that holds "one", begun in `t`'s app.
class TestEdit implements FileEditHost {
  TestEdit(this.t) {
    addTearDown(this.edit.dispose);
    this.shows("one");
    final home = this.t.store.homes.value.first;
    this.edit.start(home, home.files.file!, "a.txt");
  }

  final TestStore t;
  late final FileEdit edit = FileEdit(store: this.t.store, host: this);

  /// The file's home shows it, as it holds `text`.
  void shows(String text, {String version = "v1", FileSaveState? save}) {
    final files = HomeFilesView(
      changesFiles: true,
      hasTrash: false,
      file: textFile(text, version: version, save: save),
    );
    this.t.apply(HomesUpdate(homes: [cloudWith(files)]));
  }

  /// A page with nothing to show or ask.
  @override
  Object? noSuchMethod(Invocation invocation) => null;
}

/// Lets the app hear that an edit ended, in a microtask, then draws what
/// comes of it.
Future<void> told(WidgetTester tester) async {
  await tester.pump();
  await tester.pump();
}

const String mustUpdate =
    "This version of lexe.bot is too old, so update lexe.bot to go on";

const String ready = "Update ready";

/// Prod's Store ID, as `cfg.microsoftStoreId` gives it in prod.
const String prodStoreId = "9PD5WCV5SQ9G";

void main() {
  group("an update that is ready", () {
    testWidgets("shows over the app, and restarts keeping the drafts", (
      tester,
    ) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      final t = await pumpApp(tester, updater);
      t.store.drafts["a"] = "Half a thought";
      await tester.pump(UpdateGate.quietTime);

      expect(find.text(ready), findsOneWidget);
      expect(
        find.text(
          "Restart to finish the update. Restarting takes a few "
          "seconds.",
        ),
        findsOneWidget,
      );
      expect(find.text("lexe.bot ${FakeUpdater.version}"), findsOneWidget);
      expect(find.byType(HomeShell), findsNothing);

      await tester.tap(find.text("Restart to update"));
      await tester.pump();
      expect(updater.installs.single?.account, readyAccount.number);
      expect(updater.installs.single?.drafts, {"a": "Half a thought"});
    });

    testWidgets("waits for a running turn, then stays", (tester) async {
      final updater = FakeUpdater();
      final t = await pumpApp(tester, updater);
      t.apply(chatAt(RunView.thinking));
      updater.state.value = const UpdateReady(FakeUpdater.version);
      await tester.pump(UpdateGate.quietTime);
      expect(find.text(ready), findsNothing);
      expect(find.byType(HomeShell), findsOneWidget);

      // A turn waiting on the user's approval waits for good, so the page
      // shows over it.
      t.apply(chatAt(RunView.waitingApproval));
      await tester.pump();
      expect(find.text(ready), findsOneWidget);

      // Once shown, a turn that starts doesn't take it away.
      t.apply(chatAt(RunView.tool));
      await tester.pump();
      expect(find.text(ready), findsOneWidget);
    });

    testWidgets("waits for an edit of a file with changes to end", (
      tester,
    ) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      final edit = TestEdit(await pumpApp(tester, updater)).edit;
      edit.box.text = "two";
      await tester.pump(UpdateGate.quietTime);
      expect(find.text(ready), findsNothing);
      expect(find.byType(HomeShell), findsOneWidget);

      edit.stop();
      await told(tester);
      expect(find.text(ready), findsOneWidget);
    });

    testWidgets("waits for a save of a file to land", (tester) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      final t = TestEdit(await pumpApp(tester, updater));
      t.edit
        ..box.text = "two"
        ..save();
      t.shows("one", save: const SavingFileSaveState(waking: false));
      await tester.pump(UpdateGate.quietTime);
      expect(t.edit.saving, isTrue);
      expect(find.text(ready), findsNothing);

      t.shows("two", version: "v2");
      expect(t.edit.editing, isFalse);
      await told(tester);
      expect(find.text(ready), findsOneWidget);
    });

    testWidgets("doesn't wait for an edit of a file with no changes", (
      tester,
    ) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      final edit = TestEdit(await pumpApp(tester, updater)).edit;
      await tester.pump(UpdateGate.quietTime);
      expect(edit.editing, isTrue);
      expect(find.text(ready), findsOneWidget);
    });

    testWidgets("Later hides it for a day, keeping the app as it was", (
      tester,
    ) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      await pumpApp(tester, updater);
      await tester.pump(UpdateGate.quietTime);
      final shell = find.byType(HomeShell, skipOffstage: false);
      final before = tester.state(shell);

      await tester.tap(find.text("Later"));
      await tester.pump();
      expect(find.text(ready), findsNothing);
      expect(tester.state(shell), same(before));

      await tester.pump(const Duration(hours: 23));
      expect(find.text(ready), findsNothing);
      await tester.pump(const Duration(hours: 1));
      expect(find.text(ready), findsOneWidget);
    });

    testWidgets("waits for a minute without input, takes no key in flight, "
        "and keeps the draft under it", (tester) async {
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      final t = await pumpApp(tester, updater);
      final box = find.descendant(
        of: find.byType(Composer),
        matching: find.byType(TextField),
      );
      final almost = UpdateGate.quietTime - const Duration(seconds: 1);

      // A key, then the mouse, each start the minute over. `enterText` sends
      // no key, so the key is sent apart.
      await tester.enterText(box, "Half a thought");
      await tester.pump(almost);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyT);
      await tester.pump(almost);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: tester.getCenter(box));
      await mouse.moveBy(const Offset(10, 0));
      await tester.pump(almost);
      expect(find.text(ready), findsNothing);
      await tester.pump(const Duration(seconds: 1));
      expect(find.text(ready), findsOneWidget);

      // Nothing on the page is focused, and the app under it can't be, so
      // keys pressed as it appears press nothing and send nothing.
      final focused = FocusManager.instance.primaryFocus?.context;
      expect(focused?.findAncestorWidgetOfExactType<UpdateReadyPage>(), isNull);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(updater.installs, isEmpty);
      expect(t.dispatched.whereType<SendIntent>(), isEmpty);
      expect(find.text(ready), findsOneWidget);

      await tester.tap(find.text("Later"));
      await tester.pump();
      expect(
        find.descendant(of: box, matching: find.text("Half a thought")),
        findsOneWidget,
      );
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets("doesn't show without an updater", (tester) async {
      await pumpApp(tester, null);
      expect(find.byType(UpdateReadyPage), findsNothing);
      expect(find.byType(HomeShell), findsOneWidget);
    });
  });

  group("the must-update page", () {
    Future<TestStore> pumpMustUpdate(
      WidgetTester tester,
      Updater? updater,
    ) async {
      // The session before names the account whose drafts are carried.
      final t = TestStore()..signIn();
      t.apply(
        const SessionUpdate(
          session: UpdateRequiredSessionView(message: mustUpdate),
        ),
      );
      await tester.pumpWidget(LexeBotApp(store: t.store, updater: updater));
      await tester.pump();
      return t;
    }

    testWidgets("checks, downloads, then restarts into the update", (
      tester,
    ) async {
      final updater = FakeUpdater();
      final t = await pumpMustUpdate(tester, updater);
      t.store.drafts[""] = "A new chat's first words";
      expect(find.text(mustUpdate), findsOneWidget);

      await tester.tap(find.text("Check for the update"));
      await tester.pump();
      expect(find.text("Looking for the update"), findsOneWidget);
      expect(find.byType(FilledButton), findsNothing);

      await tester.pump(FakeUpdater.step);
      expect(find.text("Downloading the update"), findsOneWidget);

      await tester.pump(FakeUpdater.step);
      expect(find.text("lexe.bot ${FakeUpdater.version}"), findsOneWidget);
      // The page restarts itself, with no "Later", and no page over it.
      expect(find.text("Later"), findsNothing);
      expect(find.byType(UpdateReadyPage), findsNothing);

      await tester.tap(find.text("Restart to update"));
      await tester.pump();
      expect(updater.installs.single?.account, readyAccount.number);
      expect(updater.installs.single?.drafts, {"": "A new chat's first words"});
    });

    testWidgets("says when it found nothing, or failed", (tester) async {
      final updater = FakeUpdater(const UpToDate());
      await pumpMustUpdate(tester, updater);
      expect(
        find.text("There's no newer version yet. Check again soon."),
        findsOneWidget,
      );
      expect(find.text("Check again"), findsOneWidget);

      updater.state.value = const UpdateFailed("The feed isn't signed");
      await tester.pump();
      expect(find.text("The update failed"), findsOneWidget);
      expect(find.text("The feed isn't signed"), findsOneWidget);
      await tester.tap(find.text("Try again"));
      await tester.pump();
      expect(find.text("Looking for the update"), findsOneWidget);
      await tester.pump(FakeUpdater.step * 2);
    });

    testWidgets("only says so without an updater", (tester) async {
      await pumpMustUpdate(tester, null);
      expect(find.byType(UpdateRequiredPage), findsOneWidget);
      expect(find.text(mustUpdate), findsOneWidget);
      expect(find.byType(FilledButton), findsNothing);
    });

    /// The page without an updater, in a flavor whose Store product is
    /// `storeId`, if it has one.
    Future<void> pumpStorePage(WidgetTester tester, String? storeId) =>
        tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: UpdateRequiredPage(
              message: mustUpdate,
              drafts: () => null,
              microsoftStoreId: storeId,
            ),
          ),
        );

    testWidgets(
      "opens prod's page in the Microsoft Store on Windows",
      (tester) async {
        final launcher = RecordingLauncher();
        final was = UrlLauncherPlatform.instance;
        UrlLauncherPlatform.instance = launcher;
        addTearDown(() => UrlLauncherPlatform.instance = was);
        await pumpStorePage(tester, prodStoreId);

        await tester.tap(find.text("Open the Microsoft Store"));
        await tester.pump();
        expect(launcher.opened, [
          "ms-windows-store://pdp/?productid=$prodStoreId",
        ]);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.windows),
    );

    testWidgets(
      "has no Store button on Windows without a Store product",
      (tester) async {
        await pumpStorePage(tester, null);
        expect(find.text(mustUpdate), findsOneWidget);
        expect(find.byType(FilledButton), findsNothing);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.windows),
    );

    testWidgets(
      "has no Store button off Windows",
      (tester) async {
        await pumpStorePage(tester, prodStoreId);
        expect(find.text(mustUpdate), findsOneWidget);
        expect(find.byType(FilledButton), findsNothing);
      },
      variant: TargetPlatformVariant(
        {...TargetPlatform.values}..remove(TargetPlatform.windows),
      ),
    );
  });

  group("Sparkle's updater", () {
    TestWidgetsFlutterBinding.ensureInitialized();
    const channel = MethodChannel("lexe.bot/updater");
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    late Directory dataDir;
    late List<String> calls;

    /// Answers `state` with `state`, and records each call.
    void answer(Map<String, String>? state) {
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return call.method == "state" ? state : null;
      });
    }

    setUp(() {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      dataDir = Directory.systemTemp.createTempSync("updater_test");
      calls = [];
    });
    tearDown(() {
      debugDefaultTargetPlatformOverride = null;
      messenger.setMockMethodCallHandler(channel, null);
      dataDir.deleteSync(recursive: true);
    });

    test("is none in a build without one", () async {
      answer(null);
      expect(await SparkleUpdater.open(dataDir.path), isNull);
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      expect(await SparkleUpdater.open(dataDir.path), isNull);
      expect(calls, ["state"]);
    });

    test("follows Sparkle, and keeps the drafts across the restart", () async {
      answer({"kind": "downloading"});
      final updater = (await SparkleUpdater.open(dataDir.path))!;
      expect(updater.state.value, isA<UpdateDownloading>());

      // As `Updater.swift` sends a change.
      await messenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec().encodeMethodCall(
          const MethodCall("state", {"kind": "ready", "version": "0.2.0-abc"}),
        ),
        (_) {},
      );
      expect(updater.state.value, isA<UpdateReady>());
      expect((updater.state.value as UpdateReady).version, "0.2.0-abc");

      updater.check();
      const drafts = {"a": "Half a thought"};
      await updater.install((account: readyAccount.number, drafts: drafts));
      expect(calls, ["state", "check", "install"]);
      final carried = SparkleUpdater.takeDrafts(dataDir.path);
      expect(carried?.account, readyAccount.number);
      expect(carried?.drafts, drafts);
      // Taken once.
      expect(SparkleUpdater.takeDrafts(dataDir.path), isNull);

      // A file from a build before this one names no account.
      final file = File("${dataDir.path}/update-drafts.json")
        ..writeAsStringSync('{"a": "Half a thought"}');
      final older = SparkleUpdater.takeDrafts(dataDir.path);
      expect(older?.account, isNull);
      expect(older?.drafts, drafts);

      // A file that isn't drafts is forgotten.
      file.writeAsStringSync("[1]");
      expect(SparkleUpdater.takeDrafts(dataDir.path), isNull);
      expect(dataDir.listSync(), isEmpty);

      // An install with no account carries nothing, not even what an
      // earlier install kept.
      await updater.install((account: readyAccount.number, drafts: drafts));
      await updater.install((account: null, drafts: drafts));
      expect(file.existsSync(), false);
      await updater.install(null);
      expect(file.existsSync(), false);
    });

    test("carries over no deleted chat's draft", () async {
      answer({"kind": "ready", "version": "0.2.0-abc"});
      final updater = (await SparkleUpdater.open(dataDir.path))!;
      final t = TestStore()..signIn();
      final a = chatSummary("a", "Look at my notes");
      t.apply(ChatsUpdate(chats: [a, chatSummary("b", "Plan the trip")]));
      t.store.drafts
        ..["a"] = "Half a thought"
        ..["b"] = "Pack light";

      // Chat b is deleted, here or on another device.
      t.apply(ChatsUpdate(chats: [a]));
      await updater.install(t.store.draftsToCarry);
      expect(SparkleUpdater.takeDrafts(dataDir.path)?.drafts, {
        "a": "Half a thought",
      });
    });

    testWidgets("keeps no signed-out account's drafts", (tester) async {
      answer({"kind": "ready", "version": "0.2.0-abc"});
      final updater = await tester.runAsync(
        () => SparkleUpdater.open(dataDir.path),
      );
      // Only its opening asks for macOS, and a widget test must end with
      // none asked for.
      debugDefaultTargetPlatformOverride = null;
      final t = await pumpApp(tester, updater);
      t.store.drafts[""] = "A new idea";
      final kept = File("${dataDir.path}/update-drafts.json");

      // An install that didn't relaunch, as when Sparkle held none: the app
      // runs on, its drafts kept. A lock keeps them.
      await tester.runAsync(() => updater!.install(t.store.draftsToCarry));
      t
        ..apply(
          SessionUpdate(
            session: LockedSessionView(account: readyAccount.number),
          ),
        )
        ..apply(const ChatsUpdate(chats: []));
      await tester.pump();
      expect(kept.existsSync(), true);

      // A sign-out forgets them, and an install after keeps none.
      t.apply(
        const SessionUpdate(
          session: SignedOutSessionView(signUpUnfinished: false),
        ),
      );
      await tester.pump();
      expect(kept.existsSync(), false);
      await tester.runAsync(() => updater!.install(t.store.draftsToCarry));
      expect(kept.existsSync(), false);
    });
  });
}
