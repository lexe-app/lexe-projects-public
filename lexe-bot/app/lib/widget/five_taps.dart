import 'package:flutter/material.dart';

/// Five taps within two seconds call `onFive`. The child keeps its own
/// semantics without announcing the hidden action.
class FiveTaps extends StatefulWidget {
  const FiveTaps({super.key, required this.onFive, required this.child});

  final VoidCallback onFive;
  final Widget child;

  @override
  State<FiveTaps> createState() => _FiveTapsState();
}

class _FiveTapsState extends State<FiveTaps> {
  static const taps = 5;
  static const within = Duration(seconds: 2);

  final Stopwatch clock = WidgetsBinding.instance.samplingClock.stopwatch()
    ..start();
  final List<Duration> times = [];

  void tap() {
    final now = this.clock.elapsed;
    this.times.add(now);
    if (this.times.length > taps) this.times.removeAt(0);
    if (this.times.length == taps && now - this.times.first <= within) {
      this.times.clear();
      this.widget.onFive();
    }
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    onTap: this.tap,
    excludeFromSemantics: true,
    child: this.widget.child,
  );
}
