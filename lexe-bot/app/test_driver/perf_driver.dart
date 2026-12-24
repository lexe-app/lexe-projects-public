import 'dart:convert' show JsonEncoder;
import 'dart:io' show File;

import 'package:integration_test/integration_test_driver.dart';

/// Saves the frame timings reported by `integration_test/perf_test.dart`
/// to `build/perf.json` and prints them.
Future<void> main() => integrationDriver(
  responseDataCallback: (data) async {
    final json = const JsonEncoder.withIndent("  ").convert(data);
    await File("build/perf.json").writeAsString(json);
    // ignore: avoid_print
    print(json);
  },
);
