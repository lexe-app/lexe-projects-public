// Files dragged over the window and dropped, as desktop_drop's platform
// side tells of them.

import 'dart:io' show Directory, File;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

final desktop = TargetPlatformVariant.only(TargetPlatform.macOS);

/// A new folder that holds files of five bytes named `files`, and empty
/// folders named `folders`; deleted after the test.
Future<Directory> dropFolder(
  WidgetTester tester, {
  List<String> files = const [],
  List<String> folders = const [],
}) async {
  final dir = await tester.runAsync(() async {
    final dir = await Directory.systemTemp.createTemp("drop");
    for (final name in files) {
      await File("${dir.path}/$name").writeAsBytes(List.filled(5, 0));
    }
    for (final name in folders) {
      await Directory("${dir.path}/$name").create();
    }
    return dir;
  });
  addTearDown(() => tester.runAsync(() => dir!.delete(recursive: true)));
  return dir!;
}

/// Drags files from outside the window to the middle of `over`.
Future<void> dragFiles(WidgetTester tester, Finder over) async {
  final at = tester.getCenter(over);
  await _say(tester, "entered", [at.dx, at.dy]);
  await _say(tester, "updated", [at.dx, at.dy]);
  await tester.pump();
}

/// Drops the files at `paths` where they were dragged. The platform gives
/// each path with the system's separators, after the last of which `XFile`
/// finds the file's name.
Future<void> dropFiles(WidgetTester tester, List<String> paths) async {
  final system = [for (final path in paths) Uri.file(path).toFilePath()];
  await _say(tester, "performOperation", system);
  await tester.pump();
}

Future<void> _say(WidgetTester tester, String method, Object arguments) =>
    tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      "desktop_drop",
      const StandardMethodCodec().encodeMethodCall(
        MethodCall(method, arguments),
      ),
      (_) {},
    );
