import 'dart:io' show File;

import 'package:integration_test/integration_test_driver_extended.dart';

/// Saves each screenshot that the test takes on a phone to
/// `build/screenshots/<name>`.
Future<void> main() => integrationDriver(
  onScreenshot: (name, bytes, [_]) async {
    final file = File("build/screenshots/$name");
    await file.create(recursive: true);
    await file.writeAsBytes(bytes);
    return true;
  },
  responseDataCallback: null,
);
