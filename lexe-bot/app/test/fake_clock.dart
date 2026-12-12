// The clock that tests of pacing run on.

import 'package:lexe_bot/pace.dart' show PaceClock;

/// A clock that moves only when told: by a draw, a wait, or a frame.
class FakeClock implements PaceClock {
  Duration time = Duration.zero;
  final List<({Duration at, void Function() run})> timers = [];
  final List<void Function(Duration)> frames = [];

  @override
  Duration now() => this.time;

  @override
  void Function() later(Duration delay, void Function() run) {
    final timer = (at: this.time + delay, run: run);
    this.timers.add(timer);
    return () => this.timers.remove(timer);
  }

  @override
  void afterFrame(void Function(Duration rendering) run) =>
      this.frames.add(run);

  /// Ends the frame, whose rendering takes `rendering`.
  void frame([Duration rendering = Duration.zero]) {
    this.time += rendering;
    final frames = [...this.frames];
    this.frames.clear();
    for (final run in frames) {
      run(rendering);
    }
  }

  /// Waits `delay`, running each timer as it comes due.
  void wait(Duration delay) {
    final end = this.time + delay;
    while (true) {
      final due = this.timers.where((t) => t.at <= end).toList()
        ..sort((a, b) => a.at.compareTo(b.at));
      if (due.isEmpty) break;
      final next = due.first;
      this.timers.remove(next);
      if (next.at > this.time) this.time = next.at;
      next.run();
    }
    this.time = end;
  }
}
