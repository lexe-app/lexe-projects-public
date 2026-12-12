// What the render-cost and draw-cost tests share: a probe of the UI thread
// and of the engine's frames, and a measurement of the window from an act
// until the app shows what was watched for and is idle again.
//
// The UI's thread is held while a timer every 4 ms can't run: a gap of over
// 50 ms counts as held. The engine's frame timings give each frame's build
// (UI thread) and raster time.

import 'dart:async' show FutureOr, Timer;
import 'dart:developer' show Timeline;
import 'dart:io' show ProcessInfo;
import 'dart:ui' show FramePhase, FrameTiming;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:flutter/semantics.dart' show SemanticsBinding;
import 'package:lexe_bot/store.dart' show ClientStore;

/// A gap of the UI thread longer than this holds it, in microseconds.
const int held = 50000;

/// How long the UI must stay without a held gap to be idle.
const Duration quiet = Duration(milliseconds: 1500);

/// How long what is watched for may take to show, by default.
const Duration deadline = Duration(minutes: 4);

/// The sentinel line, starting `sentinel`, that ends one of the open chat's
/// last replies once it is written whole.
String? sentinelIn(ClientStore store, String sentinel) {
  final keys = store.blocks.keys;
  for (var i = keys.length - 1; i >= 0 && i >= keys.length - 4; i--) {
    if (store.blocks[keys[i]].value.content case rs.AssistantBlockContent(
      :final markdown,
      streaming: false,
    ) when markdown.isNotEmpty) {
      final line = lastLine(markdown);
      if (line != null && line.startsWith(sentinel)) return line;
    }
  }
  return null;
}

/// The last line of a reply's `markdown`: its last paragraph's, before any
/// notes, or the last of the code that holds what is past the parser's
/// bounds.
String? lastLine(List<rs.MdBlock> markdown) {
  if (markdown.last case rs.CodeMdBlock(:final text)) {
    return text.trimRight().split("\n").last;
  }
  final last = markdown.last is rs.FootnotesMdBlock && markdown.length > 1
      ? markdown[markdown.length - 2]
      : markdown.last;
  if (last case rs.ParagraphMdBlock(:final inlines) when inlines.isNotEmpty) {
    if (inlines.first case rs.TextInline(:final text)) return text;
  }
  return null;
}

/// Watches the UI thread with a timer, and keeps the engine's frame timings.
class Probe {
  Probe() {
    this.timer = Timer.periodic(const Duration(milliseconds: 4), this.tick);
    SchedulerBinding.instance.addTimingsCallback(this.onTimings);
  }

  late final Timer timer;
  int last = Timeline.now;

  /// Each gap over [held], as its start and length, in microseconds.
  final List<(int, int)> gaps = [];
  final List<FrameTiming> frames = [];

  /// What the tick waits for, and when it first saw it.
  bool Function()? watched;
  int? arrived;
  int? uiDone;

  /// What the tick marks the time of, by name, and when it first held.
  Map<String, bool Function()> marks = {};
  final Map<String, int> marked = {};

  void tick(Timer _) {
    final now = Timeline.now;
    if (now - this.last > held) this.gaps.add((this.last, now - this.last));
    this.last = now;
    for (final MapEntry(key: name, value: holds) in this.marks.entries) {
      if (!this.marked.containsKey(name) && holds()) this.marked[name] = now;
    }
    final watched = this.watched;
    if (watched != null && this.arrived == null && watched()) {
      this.arrived = now;
      // The end of the UI's work on the frame that draws it.
      SchedulerBinding.instance
        ..addPostFrameCallback((_) => this.uiDone = Timeline.now)
        ..scheduleFrame();
    }
  }

  void onTimings(List<FrameTiming> timings) => this.frames.addAll(timings);

  void close() {
    this.timer.cancel();
    SchedulerBinding.instance.removeTimingsCallback(this.onTimings);
  }

  /// Waits until no gap over [held] came for [quiet].
  Future<void> idle() async {
    final end = DateTime.now().add(deadline);
    while (DateTime.now().isBefore(end)) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
      final since = Timeline.now - quiet.inMicroseconds;
      final recent = this.gaps.any((gap) => gap.$1 + gap.$2 > since);
      if (!recent && this.last > since) return;
    }
  }

  /// Measures from `act` until `shows` holds, its frame is drawn and the UI
  /// is idle again, or until `deadline` with what was held until then; and
  /// when each of `marks` first held.
  Future<Map<String, Object?>> measure(
    bool Function() shows,
    FutureOr<void> Function() act, {
    Map<String, bool Function()> marks = const {},
    Duration deadline = deadline,
  }) async {
    final rssBefore = ProcessInfo.currentRss;
    final start = Timeline.now;
    this.arrived = null;
    this.uiDone = null;
    this.marks = marks;
    this.marked.clear();
    this.watched = shows;
    await act();
    final end = DateTime.now().add(deadline);
    var timedOut = false;
    while (this.uiDone == null && !timedOut) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
      timedOut = DateTime.now().isAfter(end);
    }
    this.watched = null;
    this.marks = {};
    if (!timedOut) await this.idle();
    final stop = Timeline.now;

    double ms(int micros) => micros / 1000;
    final gaps = [
      for (final (at, length) in this.gaps)
        if (at + length > start && at < stop) (at, length),
    ];
    final frames = [
      for (final frame in this.frames)
        if (frame.timestampInMicroseconds(FramePhase.vsyncStart) >= start &&
            frame.timestampInMicroseconds(FramePhase.vsyncStart) < stop)
          frame,
    ];
    final arrived = this.arrived;
    final uiDone = this.uiDone;
    // The first frame built after the reply arrived draws it.
    final drawing = arrived == null
        ? null
        : frames
              .where(
                (f) =>
                    f.timestampInMicroseconds(FramePhase.buildStart) >= arrived,
              )
              .firstOrNull;
    final builds = frames.map((f) => f.buildDuration.inMicroseconds).toList();
    final rasters = frames.map((f) => f.rasterDuration.inMicroseconds).toList();
    int sum(Iterable<int> values) => values.fold(0, (a, b) => a + b);
    int most(Iterable<int> values) => values.fold(0, (a, b) => a > b ? a : b);
    return {
      if (timedOut) "timedOut": true,
      "held": ms(sum(gaps.map((gap) => gap.$2))),
      "longest": ms(most(gaps.map((gap) => gap.$2))),
      "gaps": [
        for (final (at, length) in gaps) [ms(at - start), ms(length)],
      ],
      "marked": {
        for (final MapEntry(key: name, value: at) in this.marked.entries)
          name: ms(at - start),
      },
      "arrivedAfter": arrived == null ? null : ms(arrived - start),
      "uiDoneAfter": uiDone == null ? null : ms(uiDone - start),
      "shownAfter": drawing == null
          ? null
          : ms(
              drawing.timestampInMicroseconds(FramePhase.rasterFinish) - start,
            ),
      "drawingBuild": drawing == null
          ? null
          : ms(drawing.buildDuration.inMicroseconds),
      "drawingRaster": drawing == null
          ? null
          : ms(drawing.rasterDuration.inMicroseconds),
      "frames": frames.length,
      "buildSum": ms(sum(builds)),
      "buildMax": ms(most(builds)),
      "rasterSum": ms(sum(rasters)),
      "rasterMax": ms(most(rasters)),
      "semantics": SemanticsBinding.instance.semanticsEnabled,
      "rssBeforeMB": rssBefore >> 20,
      "rssAfterMB": ProcessInfo.currentRss >> 20,
    };
  }
}
