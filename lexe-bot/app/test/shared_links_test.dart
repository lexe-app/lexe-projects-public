import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/date_format.dart' show formatDayAndTime;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show ApprovalCard, ToolCallCard;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu;

import 'approval_test.dart' show openChat;
import 'fake.dart' show drawUntil, untilShown;
import 'fixtures.dart' show copies, readyAccount, syncing;
import 'model_setting_test.dart' show startOnFake;
import 'privacy_settings_test.dart' show press;
import 'settings_fixture.dart' show openSettingsRow;

List<rs.ShareView> links(ClientStore store) =>
    (store.session.value as rs.ReadySessionView).account.shares;

Future<({ClientStore store, List<rs.Intent> sent})> start(
  WidgetTester tester, {
  String scenario = "shared_links",
  double width = 320,
}) async {
  final app = await startOnFake(tester, scenario: scenario);
  tester.view.physicalSize = Size(width, 800) * tester.view.devicePixelRatio;
  await drawUntil(
    tester,
    () =>
        app.store.readCredit != null &&
        app.store.homes.value.isNotEmpty &&
        (scenario == "signed_in" ||
            (links(app.store).length == 2 &&
                app.store.homes.value.any((h) => h.sharesFiles))),
    what: "homes and account records",
  );
  return app;
}

void absent() {
  for (final label in [
    "Share",
    "Shared links",
    "Copy link",
    "Link unavailable.",
  ]) {
    expect(find.text(label), findsNothing);
  }
}

// Check booleans so a failure doesn't print a link.
void expectPrivate(WidgetTester tester, ClientStore store) {
  final root = tester.binding.renderViews.single.owner!.semanticsOwner!;
  final semantics = root.rootSemanticsNode!.toStringDeep();
  final widgets = tester.allWidgets;
  for (final share in links(store)) {
    for (final secret in [share.id, share.link]) {
      expect(semantics.contains(secret), isFalse);
      expect(
        widgets.any(
          (w) =>
              w.key.toString().contains(secret) ||
              (w is RichText && w.text.toPlainText().contains(secret)) ||
              (w is Tooltip && (w.message ?? "").contains(secret)),
        ),
        isFalse,
      );
    }
  }
}

Future<void> copy(
  WidgetTester tester,
  ClientStore store,
  List<String> clipboard,
  rs.ShareView share,
  Finder button,
) async {
  expectPrivate(tester, store);
  final target = find.ancestor(
    of: button,
    matching: find.byType(OutlinedButton),
  );
  expect(tester.getSize(target).height, greaterThanOrEqualTo(44));
  final before = clipboard.length;
  await press(tester, button);
  expect(clipboard.length, before + 1);
  expect(clipboard.last == share.link, isTrue);
  expect(find.text("Link copied"), findsOne);
  expectPrivate(tester, store);
}

Future<void> files(WidgetTester tester, ClientStore store) async {
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: FilesPage(store: store),
      ),
    ),
  );
  if (store.selectedHome?.state is rs.AsleepHomeState) {
    await untilShown(tester, find.text("Wake now"));
    await tester.tap(find.text("Wake now"));
  }
  await drawUntil(
    tester,
    () => find.text("data.csv").evaluate().isNotEmpty,
    what: "Cloud's files",
    within: const Duration(seconds: 40),
  );
  await tester.pumpAndSettle();
}

Future<void> openSharedLinks(WidgetTester tester, ClientStore store) async {
  await openOverview(tester, store);
  await openSettingsRow(tester, "Shared links");
}

Future<void> menu(WidgetTester tester, String name) async {
  await press(tester, find.byTooltip("More for $name"));
  await tester.pumpAndSettle();
}

Future<void> askShare(WidgetTester tester, String name) async {
  await menu(tester, name);
  await tester.tap(find.text("Share"));
  await tester.pumpAndSettle();
  expect(find.text("Share $name?"), findsOne);
  expect(find.text("Anyone with the link can read this copy."), findsOne);
}

Future<void> chat(WidgetTester tester, ClientStore store, String title) async {
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: store)),
      ),
    ),
  );
  await tester.runAsync(() => openChat(store, title));
  await drawUntil(tester, () => store.chat.value?.title == title, what: title);
  await untilShown(tester, find.byType(ToolCallCard));
}

/// Opens the native Settings page and optionally its Shared links detail.
Future<void> openOverview(
  WidgetTester tester,
  ClientStore store, {
  bool sharedLinks = false,
}) async {
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => unawaited(
                openSettings(
                  context,
                  store,
                  onChat: store.openChat,
                  sharedLinks: sharedLinks,
                ),
              ),
              child: const Text("Open"),
            ),
          ),
        ),
      ),
    ),
  );
  await press(tester, find.text("Open"));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets("chat has no Copy link by default", (tester) async {
    final app = await start(tester, scenario: "signed_in");
    // Keep the approved email above the last turn in view.
    tester.view.physicalSize =
        const Size(390, 1800) * tester.view.devicePixelRatio;
    await chat(tester, app.store, "Weekly report");
    absent();
  });

  testWidgets("each approved call copies its own link until stopped", (
    tester,
  ) async {
    final (:store, :sent) = await start(tester);
    final clipboard = copies(tester);
    await chat(tester, store, "Share the notes");
    await untilShown(tester, find.text("Allow"));
    expect(find.text("Allow: Share this file", findRichText: true), findsOne);
    expect(
      find.text("Anyone with the link can read the shared copy."),
      findsOne,
    );
    expect(find.text('File "interview.txt"'), findsOne);
    expect(find.text('Path "~/notes/interview.txt"'), findsOne);
    expect(find.text("Always allow"), findsNothing);
    final button = find.text("Copy link");
    expect(button, findsOne);
    expect(
      find.descendant(of: find.byType(ApprovalCard), matching: button),
      findsNothing,
    );
    expectPrivate(tester, store);
    await press(tester, find.text("Allow"));
    await drawUntil(
      tester,
      () =>
          store.chat.value?.run == rs.RunView.idle &&
          links(store).length == 3 &&
          button.evaluate().length == 2,
      what: "two approved calls with links",
    );
    expect(sent.whereType<rs.ApproveIntent>().single.allow, isTrue);
    expect(clipboard.length, 0);
    for (final name in ["summary.md", "interview.txt"]) {
      final card = find.ancestor(
        of: find.text("Shared  $name", findRichText: true),
        matching: find.byType(ToolCallCard),
      );
      final share = links(store).singleWhere((s) => s.fileName == name);
      final copyHere = find.descendant(of: card, matching: button);
      await copy(tester, store, clipboard, share, copyHere);
    }

    final summary = links(store).singleWhere((s) => s.fileName == "summary.md");
    store.dispatch(
      rs.StopShareIntent(id: summary.id, revision: summary.revision),
    );
    await untilShown(tester, find.text("Link unavailable."));
    expect(button, findsOne);
    store.session.value = syncing(
      const rs.LiveSyncState(),
      firstSync: true,
    ).session;
    await tester.pump();
    absent();
  });

  testWidgets("a denied call offers no link at large text", (tester) async {
    final store = (await start(tester)).store;
    tester.view.physicalSize =
        const Size(320, 1800) * tester.view.devicePixelRatio;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await chat(tester, store, "Share the notes");
    await untilShown(tester, find.text("Deny"));
    await press(tester, find.text("Deny"));
    await drawUntil(
      tester,
      () =>
          store.chat.value?.run == rs.RunView.idle &&
          find.text("Denied").evaluate().isNotEmpty,
      what: "the denied call",
    );
    expect(find.text("Copy link"), findsOne);
    expect(find.text("Link unavailable."), findsNothing);
    expect(links(store).length, 2);
  });

  testWidgets("a clipboard error keeps the link private", (tester) async {
    final store = (await start(tester)).store;
    await openSharedLinks(tester, store);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == "Clipboard.setData") {
          throw PlatformException(
            code: "failed",
            message: (call.arguments as Map)["text"] as String,
          );
        }
        return null;
      },
    );
    await press(tester, find.text("Copy link").first);
    await untilShown(tester, find.text("Couldn't copy the link."));
    expect(find.text("Link copied"), findsNothing);
    expectPrivate(tester, store);
  });

  testWidgets("Files has no Share by default", (tester) async {
    final app = await start(tester, scenario: "signed_in");
    await files(tester, app.store);
    await menu(tester, "data.csv");
    expect(find.text("Download"), findsOne);
    absent();
  });

  testWidgets("Share asks first, waits and copies the new record", (
    tester,
  ) async {
    final (:store, :sent) = await start(tester);
    final clipboard = copies(tester);
    await files(tester, store);
    await menu(tester, "notes");
    expect(find.text("Rename"), findsOne);
    expect(find.text("Share"), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    await tester.tap(find.text("notes"));
    await untilShown(tester, find.text("summary.md"));
    await askShare(tester, "summary.md");
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    await askShare(tester, "summary.md");
    expect(sent.whereType<rs.ShareFileIntent>(), isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, "Share"));
    await untilShown(tester, find.text("Sharing summary.md…"));
    final cloud = store.homes.value.singleWhere((h) => h.name == "Cloud");
    expect(sent.whereType<rs.ShareFileIntent>(), [
      rs.ShareFileIntent(home: cloud.id, path: "notes/summary.md"),
    ]);
    final more = tester.widget<MoreMenu>(
      find.byWidgetPredicate(
        (w) => w is MoreMenu && w.tooltip == "More for summary.md",
      ),
    );
    expect(
      more.items.singleWhere((i) => i.label == "Share").onSelected,
      isNull,
    );
    await untilShown(tester, find.text("Copy link"));
    await tester.pumpAndSettle();
    expect(find.text("Shared summary.md"), findsOne);
    expect(clipboard.length, 0);
    // The chat already shared a copy with the same name.
    final share = links(
      store,
    ).singleWhere((s) => s.fileName == "summary.md" && s.source == null);
    await copy(tester, store, clipboard, share, find.text("Copy link"));
    await press(tester, find.text("You can stop sharing in Shared links."));
    await tester.pumpAndSettle();
    expect(find.text("Shared links").hitTestable(), findsOne);
    expect(find.text("Stop sharing"), findsNWidgets(3));
    await press(tester, find.widgetWithText(TextButton, "Settings"));
    await tester.pumpAndSettle();
    await press(tester, find.text("Back to chats"));
    await tester.pumpAndSettle();
    await press(tester, find.text("Dismiss"));
    expect(find.text("Shared summary.md"), findsNothing);
  });

  testWidgets("Files can dismiss and retry a failed share", (tester) async {
    final store = (await start(tester)).store;
    const why = "The copy was not shared. The file could not be read.";
    await files(tester, store);
    for (var attempt = 0; attempt < 2; attempt++) {
      await askShare(tester, "server.log");
      await tester.tap(find.widgetWithText(FilledButton, "Share"));
      await untilShown(tester, find.text(why));
      await tester.pumpAndSettle();
      expect(find.text("Copy link"), findsNothing);
      await press(tester, find.text("Dismiss"));
      expect(find.text(why), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await files(tester, store);
      expect(find.text(why), findsNothing);
    }
  });

  testWidgets("Settings has no shared links by default", (tester) async {
    final app = await start(tester, scenario: "signed_in");
    await openOverview(tester, app.store);
    expect(find.text("Delete account"), findsWidgets);
    absent();
  });

  testWidgets("a home or a record alone keeps Shared links visible", (
    tester,
  ) async {
    final store = (await start(tester)).store;
    final homes = store.homes.value;
    await openSharedLinks(tester, store);
    store.homes.value = [];
    await tester.pump();
    expect(find.textContaining("Home unavailable · "), findsNWidgets(2));
    store.homes.value = homes;
    store.session.value = const rs.ReadySessionView(account: readyAccount);
    await tester.pump();
    expect(
      find.text("In Files, open a file’s menu and choose Share."),
      findsOne,
    );
    expect(find.text("Copy link"), findsNothing);
    expect(find.text("Stop sharing"), findsNothing);
  });

  testWidgets("Settings copies and stops only the confirmed revision", (
    tester,
  ) async {
    final (:store, :sent) = await start(tester);
    final clipboard = copies(tester);
    await openOverview(tester, store, sharedLinks: true);
    expect(find.text("Shared links"), findsOne);
    final cloud = links(store).first;
    expect(find.text("summary.md"), findsOne);
    expect(
      find.text("Cloud · ${formatDayAndTime(cloud.publishedAt)}"),
      findsOne,
    );
    expect(find.text("terms.txt"), findsOne);
    expect(find.textContaining("Work laptop · "), findsOne);
    expect(clipboard.length, 0);
    await copy(tester, store, clipboard, cloud, find.text("Copy link").first);

    Future<void> ask() async {
      await press(tester, find.text("Stop sharing").first);
      await tester.pumpAndSettle();
      expect(find.text("Stop sharing summary.md?"), findsOne);
      expect(
        find.text(
          "The link will stop working. Anyone who already saved a copy keeps it.",
        ),
        findsOne,
      );
    }

    await ask();
    await tester.tap(find.text("Cancel"));
    await tester.pumpAndSettle();
    await ask();
    expect(sent.whereType<rs.StopShareIntent>(), isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, "Stop sharing"));
    await drawUntil(
      tester,
      () => links(store).length == 1,
      what: "the stopped record to disappear",
    );
    await tester.pumpAndSettle();
    final stop = sent.whereType<rs.StopShareIntent>().single;
    expect(stop.id == cloud.id, isTrue);
    expect(stop.revision, cloud.revision);
    expect(find.text("summary.md"), findsNothing);
    expect(find.text("Copy link"), findsOne);
  });

  testWidgets("an offline stop wraps at large text and hides both actions", (
    tester,
  ) async {
    final (:store, :sent) = await start(tester, width: 390);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await openSharedLinks(tester, store);
    const notice =
        "This link stays live until the computer that shared it is back "
        "and stops sharing.";
    const stopping = "Stopping… $notice";
    expect(find.textContaining(notice), findsNothing);
    await press(tester, find.text("Stop sharing").last);
    await tester.pumpAndSettle();
    expect(find.text("Stop sharing terms.txt?"), findsOne);
    expect(
      find.text("$notice Anyone who already saved a copy keeps it."),
      findsOne,
    );
    await tester.tap(find.widgetWithText(FilledButton, "Stop sharing"));
    await drawUntil(
      tester,
      () => find.text(stopping).evaluate().isNotEmpty,
      what: "the offline notice",
    );
    await tester.pumpAndSettle();
    expect(sent.whereType<rs.StopShareIntent>().length, 1);
    expect(find.text("Copy link"), findsOne);
    expect(find.text("Stop sharing"), findsOne);
    await tester.ensureVisible(find.text(stopping));
    await tester.pump();
    expect(tester.widget<Text>(find.text(stopping)).maxLines, isNull);
    expect(tester.takeException(), isNull);
  });
}
