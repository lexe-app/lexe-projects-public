import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/date_format.dart' show formatDayAndTime;
import 'package:lexe_bot/store.dart' show ClientStore;

import 'fake.dart' show drawUntil;
import 'fixtures.dart' show copies, readyAccount;
import 'model_setting_test.dart' show showSettings, startOnFake;
import 'privacy_settings_test.dart' show press;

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
  final before = clipboard.length;
  await press(tester, button);
  expect(clipboard.length, before + 1);
  expect(clipboard.last == share.link, isTrue);
  expect(find.text("Link copied"), findsOne);
  expectPrivate(tester, store);
}

void main() {
  testWidgets("Settings has no shared links by default", (tester) async {
    final app = await start(tester, scenario: "signed_in");
    await showSettings(tester, app.store);
    expect(find.text("Delete account"), findsWidgets);
    absent();
  });

  testWidgets("a home or a record alone keeps Shared links visible", (
    tester,
  ) async {
    final store = (await start(tester)).store;
    final homes = store.homes.value;
    await showSettings(tester, store);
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
    await showSettings(tester, store);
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
    await showSettings(tester, store);
    await press(tester, find.text("Stop sharing").last);
    await tester.pumpAndSettle();
    expect(find.text("Stop sharing terms.txt?"), findsOne);
    await tester.tap(find.widgetWithText(FilledButton, "Stop sharing"));
    const notice =
        "Stopping… This link stays live until the computer that "
        "shared it is back and stops sharing.";
    await drawUntil(
      tester,
      () => find.text(notice).evaluate().isNotEmpty,
      what: "the offline notice",
    );
    await tester.pumpAndSettle();
    expect(sent.whereType<rs.StopShareIntent>().length, 1);
    expect(find.text("Copy link"), findsOne);
    expect(find.text("Stop sharing"), findsOne);
    await tester.ensureVisible(find.text(notice));
    await tester.pump();
    expect(tester.widget<Text>(find.text(notice)).maxLines, isNull);
    expect(tester.takeException(), isNull);
  });
}
