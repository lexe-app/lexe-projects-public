// The Files page on the fake, on a device: "Cloud"'s top folder, an empty
// one, an upload under way beside the question whether to replace a file,
// a picture, text, an SVG and markdown open, and a rename the home refuses;
// in a desktop's window, files dragged over the folder and over a chat. It
// screenshots each, in light and in dark.
//
// `just flow <platform>` runs the others; this runs alone, as
// `flutter test integration_test/files_test.dart -d macos --flavor design`.

import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeKind, HomeView, ListedFolderState, OnlineHomeState, Pays;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodCall, StandardMethodCodec;
import 'package:flutter_svg/flutter_svg.dart' show SvgPicture;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxBreakpoints;
import 'package:lexe_bot/transfers.dart' show MovingTransfer, filePiece;
import 'package:lexe_bot/widget/drop.dart' show FileDrop;

import 'harness.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  for (final themeMode in themeModes) {
    testWidgets("Cloud's files, ${themeMode.name}", (tester) async {
      sizeWindow(tester);
      final store = ClientStore.client(
        AppClient.fake(scenario: "connections_none", pays: Pays.here),
      );
      final h = Harness(tester, themeMode: themeMode, store: store);
      await h.start();
      await tour(h);
    });
  }
}

Finder within(Finder finder) =>
    find.descendant(of: find.byType(FilesPage), matching: finder);

/// Tells the app what desktop_drop's platform side would, of files dragged
/// to the middle of `over`.
Future<void> drag(Harness h, String method, Finder over) {
  final at = h.tester.getCenter(over);
  final call = MethodCall(method, [at.dx, at.dy]);
  return h.tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    "desktop_drop",
    const StandardMethodCodec().encodeMethodCall(call),
    (_) {},
  );
}

/// Shoots files dragged over `over`, as `name`.
Future<void> shootDrag(Harness h, Finder over, String name) async {
  await drag(h, "entered", over);
  await drag(h, "updated", over);
  await h.shoot(name);
  await drag(h, "exited", over);
}

Future<void> tour(Harness h) async {
  HomeView cloud() =>
      h.store.homes.value.firstWhere((home) => home.kind == HomeKind.cloud);
  await h.untilThat("Cloud's session", () {
    final home = cloud();
    return home.state is OnlineHomeState && home.files.changesFiles;
  });

  await h.tap(find.byTooltip("Files"));
  await h.until(within(find.text("archive.zip")));
  await h.shoot("110-files-folder");

  await h.tap(within(find.text("notes")));
  await h.until(within(find.text("drafts")));
  await h.tap(within(find.text("drafts")));
  await h.until(within(find.text("This folder is empty.")));
  await h.shoot("110-files-empty");

  // Back up to the top, where an upload goes beside a file it would replace.
  await h.tap(within(find.widgetWithText(TextButton, "Cloud")));
  await h.until(within(find.text("archive.zip")));
  final listed = cloud().files.folder!.state as ListedFolderState;
  final transfers = h.store.transfers;
  await transfers.upload(cloud().id, "", [
    XFile.fromData(Uint8List(12 * filePiece), path: "survey-results.csv"),
    XFile.fromData(Uint8List(2400), path: "data.csv"),
  ], listed.entries);
  await h.untilThat(
    "the upload half-way",
    () => transfers.all.any(
      (t) => t.state is MovingTransfer && t.done >= 5 * filePiece,
    ),
  );
  await h.shoot("110-files-upload", settle: Duration.zero);
  await h.untilThat(
    "the upload listed",
    () => switch (cloud().files.folder?.state) {
      ListedFolderState(:final entries) => entries.any(
        (entry) => entry.name == "survey-results.csv",
      ),
      _ => false,
    },
  );
  await h.shoot("110-files-replace");
  await h.tap(within(find.text("Skip")));

  await h.tap(within(find.text("logo.png")));
  await h.until(
    find.byWidgetPredicate(
      (widget) => widget is Image && widget.semanticLabel == "logo.png",
    ),
  );
  await h.shoot("110-files-picture");
  await h.tap(within(find.text("Back to Cloud")));

  await h.tap(within(find.text("data.csv")));
  await h.until(within(find.textContaining("Germany,42,EUR")));
  await h.shoot("120-files-text");
  await h.tap(within(find.text("Back to Cloud")));

  // An SVG of 40,000 cells, read by ranges.
  await h.tap(within(find.text("heatmap.svg")));
  final heatmap = find.byWidgetPredicate(
    (widget) => widget is SvgPicture && widget.semanticsLabel == "heatmap.svg",
  );
  await h.untilThat(
    "the SVG drawn",
    () => heatmap.evaluate().isNotEmpty && h.tester.getSize(heatmap).height > 0,
  );
  await h.shoot("120-files-svg");
  await h.tap(within(find.text("Back to Cloud")));

  await h.tap(within(find.text("companies")));
  await h.tap(within(find.text("acme")));
  await h.tap(within(find.text("brief.md")));
  await h.until(within(find.text("Key people")));
  await h.shoot("120-files-markdown");
  // The file is longer than the screen, so its Back is out of view.
  await h.tap(within(find.widgetWithText(TextButton, "Cloud")));
  await h.until(within(find.text("archive.zip")));

  final view = h.tester.view;
  final wide =
      view.physicalSize.width / view.devicePixelRatio >= LxBreakpoints.wide;
  if (wide) await shootDrag(h, within(find.byType(FileDrop)), "120-files-drop");

  await h.tap(within(find.byTooltip("More for data.csv")));
  await h.tap(find.text("Rename").last);
  await h.tester.enterText(find.byType(TextField).last, "logo.png");
  await h.tap(find.widgetWithText(FilledButton, "Rename"));
  await h.until(within(find.text("logo.png is already there.")));
  await h.shoot("110-files-refusal");

  if (wide) {
    await h.tap(within(find.byTooltip("Close")));
    await h.until(find.byType(ChatPane));
    await shootDrag(h, find.byType(ChatPane), "120-chat-drop");
  }
}
