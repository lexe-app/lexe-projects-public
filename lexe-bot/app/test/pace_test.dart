// A streaming reply's redraws, paced by what they cost, on a fake clock.

import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/pace.dart' show Pacer, paceFloor;

import 'fake_clock.dart' show FakeClock;

/// A pacer whose draws each take `script`, what it drew, and when.
({FakeClock clock, List<(String, Duration)> drawn, Pacer<String> pacer}) paced(
  Duration script,
) {
  final clock = FakeClock();
  final drawn = <(String, Duration)>[];
  final pacer = Pacer<String>(
    draw: (text) {
      drawn.add((text, clock.time));
      clock.time += script;
    },
    clock: clock,
  );
  return (clock: clock, drawn: drawn, pacer: pacer);
}

Duration ms(int ms) => Duration(milliseconds: ms);

void main() {
  test("draws each text at once if drawing costs under the floor", () {
    // Under the floor between them: half each, in script and rendering.
    final half = paceFloor ~/ 2;
    final (:clock, :drawn, :pacer) = paced(half - ms(1));
    for (var i = 0; i < 20; i++) {
      pacer.update("text $i", streaming: true);
      clock
        ..frame(half)
        ..wait(ms(5));
    }
    expect(drawn.map((d) => d.$1), [for (var i = 0; i < 20; i++) "text $i"]);
  });

  test("draws nothing for four times a draw's cost after it", () {
    // 50 ms of script and 150 of rendering: 200 ms.
    final (:clock, :drawn, :pacer) = paced(ms(50));
    pacer.update("text 0", streaming: true);
    clock.frame(ms(150));
    final ended = clock.time;
    for (var i = 1; i <= 15; i++) {
      clock.wait(ms(50));
      pacer.update("text $i", streaming: true);
    }
    expect(clock.time - ended, ms(750));
    expect(drawn.map((d) => d.$1), ["text 0"]);

    clock.wait(ms(50));
    expect(drawn.map((d) => d.$1), ["text 0", "text 15"]);
    expect(drawn[1].$2 - ended, ms(800));
  });

  test("holds the next draw while one whose own time passes the floor "
      "shows", () {
    final (:clock, :drawn, :pacer) = paced(ms(200));
    pacer
      ..update("text 0", streaming: true)
      ..update("text 1", streaming: true);
    clock.wait(ms(1000));
    expect(drawn.map((d) => d.$1), ["text 0"]);

    clock.frame();
    final ended = clock.time;
    clock.wait(ms(800));
    expect(drawn.map((d) => d.$1), ["text 0", "text 1"]);
    expect(drawn[1].$2 - ended, ms(800));
  });

  test("draws the stream's end at once", () {
    final (:clock, :drawn, :pacer) = paced(ms(200));
    pacer.update("text 0", streaming: true);
    clock
      ..frame()
      ..wait(ms(10));
    pacer
      ..update("text 1", streaming: true)
      ..update("text 2", streaming: false);
    expect(drawn.map((d) => d.$1), ["text 0", "text 2"]);

    // Nothing held is drawn after it.
    clock
      ..frame()
      ..wait(ms(10000));
    expect(drawn.map((d) => d.$1), ["text 0", "text 2"]);
  });

  test("draws the latest text once the hold has passed", () {
    final (:clock, :drawn, :pacer) = paced(ms(100));
    pacer.update("text 0", streaming: true);
    clock.frame();
    for (var i = 1; i <= 3; i++) {
      clock.wait(ms(10));
      pacer.update("text $i", streaming: true);
    }
    clock.wait(ms(10000));
    expect(drawn.map((d) => d.$1), ["text 0", "text 3"]);
  });

  test("draws nothing held once stopped", () {
    final (:clock, :drawn, :pacer) = paced(ms(100));
    pacer.update("text 0", streaming: true);
    clock.frame();
    pacer
      ..update("text 1", streaming: true)
      ..stop();
    clock.wait(ms(10000));
    expect(drawn.map((d) => d.$1), ["text 0"]);
  });
}
