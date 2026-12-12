import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/logger.dart' as logger;

void main() {
  test("logs at the first level that RUST_LOG names for every module", () {
    expect(logger.levelOf(""), logger.Level.info);
    expect(logger.levelOf("nonsense"), logger.Level.info);
    expect(logger.levelOf("lexe_bot=trace"), logger.Level.info);
    expect(logger.levelOf("warn,lexe_bot=error"), logger.Level.warn);
    expect(logger.levelOf("lexe_bot=trace,DEBUG,error"), logger.Level.debug);
  });

  test("formats a line as Rust's read, with D for Dart", () {
    final now = DateTime.fromMicrosecondsSinceEpoch(1682371943448209);
    expect(
      logger.formatLine(logger.Level.info, "Opened", now),
      "1682371943.448209 D  INFO Opened",
    );
    expect(
      logger.formatLine(logger.Level.error, "Failed", now),
      "1682371943.448209 D ERROR Failed",
    );
  });
}
