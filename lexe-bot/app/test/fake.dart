// The fake over the real core, which Flutter's build hook builds, as the
// app's store holds it: for tests of what the app shows of a scenario.

import 'dart:io' show Directory;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Pays;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/files.dart' show safePdfName;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/transfers.dart'
    show ClientFileCalls, FileCalls, PlatformSaver, Saver;

/// A store over the fake in `scenario`, closed as the test ends, for an app
/// that `pays` as said. Its calls on files are those `fileCalls` makes of
/// the fake's, if given, and its downloads go where `saver` puts them.
ClientStore startFake(
  String scenario, {
  Pays pays = Pays.here,
  FileCalls Function(FileCalls fake)? fileCalls,
  Saver saver = const PlatformSaver(),
}) {
  final client = AppClient.fake(scenario: scenario, pays: pays);
  final calls = ClientFileCalls(client);
  final store = ClientStore.client(
    client,
    fileCalls: fileCalls?.call(calls) ?? calls,
    saver: saver,
  );
  addTearDown(store.close);
  return store;
}

/// Puts downloads in a folder of the test's own, deleted as it ends: kept
/// there, as on a desktop, unless not `keeps`, when each is handed over, as
/// to a phone's share sheet. Unless it `chooses`, it places none, as a save
/// dialog closed without a place.
class TestSaver implements Saver {
  TestSaver({this.keeps = true, this.chooses = true}) {
    addTearDown(() => this.folder.delete(recursive: true));
  }

  final Directory folder = Directory.systemTemp.createTempSync("downloads");

  @override
  final bool keeps;

  final bool chooses;

  /// The name suggested for each file, in order.
  final List<String> suggested = [];

  /// Each file handed over, by its path.
  final List<String> handedOver = [];

  @override
  Future<String?> place(String name) async {
    this.suggested.add(name);
    return this.chooses ? "${this.folder.path}/$name" : null;
  }

  @override
  Future<void> handOver(String path) async => this.handedOver.add(path);

  @override
  Future<String> previewPlace(String name) async {
    final previews = Directory("${this.folder.path}/previews");
    await previews.create();
    return "${previews.path}/${safePdfName(name)}";
  }
}

/// Waits until `done` holds, for ten seconds at most.
Future<void> until(bool Function() done) async {
  final end = DateTime.now().add(const Duration(seconds: 10));
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail("Timed out");
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

/// Draws until `finder` finds something, as the fake answers outside the
/// test's fake clock, for ten seconds at most.
Future<void> untilShown(WidgetTester tester, Finder finder) =>
    drawUntil(tester, () => finder.evaluate().isNotEmpty, what: "$finder");

/// Draws until `done` holds, for ten seconds at most. The fake answers
/// outside the test's fake clock, and what the app does with each answer
/// waits on it, so each turn lets both go on.
Future<void> drawUntil(
  WidgetTester tester,
  bool Function() done, {
  String what = "the test's condition",
}) async {
  final end = DateTime.now().add(const Duration(seconds: 10));
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail("Timed out waiting for $what");
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
  }
}

/// Waits for `done` outside the test's fake clock, then draws.
Future<void> waitFor(WidgetTester tester, bool Function() done) async {
  await tester.runAsync(() => until(done));
  await tester.pumpAndSettle();
}
