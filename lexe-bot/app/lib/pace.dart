// A reply costly to draw would hold the app while it streams, so its redraws
// are paced by what they cost. A draw that cost `t`, of [paceFloor] or more,
// holds the next until [paceHold] times `t` after it ended. The draw that
// ends the stream comes at once, and a held draw draws the latest value.

import 'dart:async' show Timer;

import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;

/// A draw that costs less than this fits in one frame at 60 Hz, so it holds
/// nothing.
const Duration paceFloor = Duration(milliseconds: 16);

/// How long a draw holds the next, in multiples of what it cost.
const int paceHold = 4;

/// Time, as a [Pacer] reads it.
abstract interface class PaceClock {
  /// Now, since a fixed time.
  Duration now();

  /// Runs `run` after `delay`; returns what cancels it.
  void Function() later(Duration delay, void Function() run);

  /// Runs `run` once the frame that shows what was just drawn has ended,
  /// with how long that frame took.
  void afterFrame(void Function(Duration rendering) run);
}

/// The app's clock. A draw made while a frame builds shows in that frame,
/// which is timed from the draw. One made between frames shows in the next,
/// which is timed from its start, so the idle wait for it isn't counted.
/// Either ends at the frame's post-frame callbacks, once its build, layout,
/// paint and semantics are done.
class FrameClock implements PaceClock {
  final Stopwatch _watch = Stopwatch()..start();

  @override
  Duration now() => this._watch.elapsed;

  @override
  void Function() later(Duration delay, void Function() run) =>
      Timer(delay, run).cancel;

  @override
  void afterFrame(void Function(Duration rendering) run) {
    final binding = SchedulerBinding.instance;
    void measure(Duration start) =>
        binding.addPostFrameCallback((_) => run(this.now() - start));
    switch (binding.schedulerPhase) {
      case SchedulerPhase.idle || SchedulerPhase.postFrameCallbacks:
        binding.scheduleFrameCallback((_) => measure(this.now()));
      default:
        measure(this.now());
    }
  }
}

/// Draws the values it is given, paced as this file says. A draw's cost is
/// its own time and that of the frame that shows it.
class Pacer<T extends Object> {
  Pacer({required this.draw, required this.clock});

  final void Function(T value) draw;
  final PaceClock clock;

  /// The latest value, until drawn.
  T? _pending;

  /// No streaming draw before this time. It is null while a draw whose own
  /// time reached [paceFloor] waits for its frame.
  Duration? _until = Duration.zero;

  /// The latest draw's own time.
  Duration _script = Duration.zero;
  bool _measuring = false;
  void Function()? _cancel;

  /// Draws `value` now, or once the last draw's hold has passed.
  void update(T value, {required bool streaming}) {
    this._pending = value;
    final until = this._until;
    if (!streaming || (until != null && this.clock.now() >= until)) {
      this._flush();
    } else {
      this._wait();
    }
  }

  /// Drops what is held, for a reply no longer shown.
  void stop() {
    this._cancel?.call();
    this._cancel = null;
    this._pending = null;
  }

  /// Draws what is held when the hold has passed, if its end is known.
  void _wait() {
    final until = this._until;
    if (this._cancel != null || until == null) return;
    this._cancel = this.clock.later(until - this.clock.now(), this._flush);
  }

  void _flush() {
    this._cancel?.call();
    this._cancel = null;
    final pending = this._pending;
    if (pending == null) return;
    this._pending = null;

    final start = this.clock.now();
    this.draw(pending);
    this._script = this.clock.now() - start;
    if (this._script >= paceFloor) this._until = null;
    if (this._measuring) return;

    // Once the frame that shows the draw ends, its cost and hold are known.
    this._measuring = true;
    this.clock.afterFrame((rendering) {
      this._measuring = false;
      final cost = this._script + rendering;
      final now = this.clock.now();
      final until = cost < paceFloor ? Duration.zero : now + cost * paceHold;
      this._until = until;
      if (this._pending == null) return;
      if (now >= until) {
        this._flush();
      } else {
        this._wait();
      }
    });
  }
}
