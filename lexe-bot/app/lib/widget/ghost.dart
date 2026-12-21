// The ghost of `brand/lexe.bot/mark.svg`, drawn before the name in the
// wordmark, and bots' ghosts.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show GhostColor, GhostShape;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show LxPalette;
import 'package:lexe_bot/widget/ghost_shapes.dart'
    show ghostBox, ghostColor, ghostPath, markBox;

/// The ghost before the name in the wordmark, for the name in `fontSize`, in
/// `color`, in the kit's proportions: the name's l is 30 units tall, the
/// ghost 48.03, centered on the l, with 12.65 units from the ghost's ink to
/// the l's. Its box has the ghost's width and that gap, and no height, so on
/// the name's baseline it neither grows the line nor moves the name.
class LxGhost extends StatelessWidget {
  const LxGhost({super.key, required this.fontSize, required this.color});

  final double fontSize;
  final Color color;

  /// The l of the wordmark's face, Hubot Sans in bold as the app draws it, in
  /// em: its height, and where its ink starts in its advance.
  static const double _lHeight = 0.729;
  static const double _lInkStart = 0.07;

  /// One of the kit's units, in em: the l is 30 of them.
  static const double _unit = _lHeight / 30;

  /// The ghost's size, in the kit's units, as `mark.svg`'s viewBox.
  static const Size _size = Size(39.09, 48.03);

  @override
  Widget build(BuildContext context) {
    final width = (_size.width + 12.65) * _unit - _lInkStart;
    return CustomPaint(
      size: Size(width * this.fontSize, 0),
      painter: _GhostPainter(fontSize: this.fontSize, color: this.color),
    );
  }
}

class _GhostPainter extends CustomPainter {
  _GhostPainter({required this.fontSize, required this.color});

  final double fontSize;
  final Color color;

  /// `mark.svg`'s path, in the kit's units.
  static final Path _path = _parse(_d);

  @override
  void paint(Canvas canvas, Size size) {
    // From the baseline, up to the l's middle, then up half the ghost.
    final unit = LxGhost._unit * this.fontSize;
    final top =
        -(LxGhost._lHeight * this.fontSize + LxGhost._size.height * unit) / 2;
    canvas
      ..translate(0, top)
      ..scale(unit)
      ..drawPath(_path, Paint()..color = this.color);
  }

  @override
  bool shouldRepaint(_GhostPainter old) =>
      old.fontSize != this.fontSize || old.color != this.color;
}

/// A bot's ghost, `size` across, in its color for the theme. A color this
/// version doesn't know draws in the secondary grey, and a shape it doesn't
/// know as lexe.bot's own ghost. Decoration: the bot's name beside it is the
/// label.
class BotGhost extends StatelessWidget {
  const BotGhost({
    super.key,
    required this.color,
    required this.shape,
    required this.size,
  });

  final GhostColor? color;
  final GhostShape? shape;
  final double size;

  @override
  Widget build(BuildContext context) {
    final color = this.color;
    final shape = this.shape;
    return CustomPaint(
      size: Size.square(this.size),
      painter: _BotGhostPainter(
        path: shape == null
            ? _GhostPainter._path
            : _BotGhostPainter._paths[shape]!,
        box: shape == null ? markBox : ghostBox,
        color: color == null
            ? LxPalette.of(context).fgSecondary
            : ghostColor(color, Theme.of(context).brightness),
      ),
    );
  }
}

class _BotGhostPainter extends CustomPainter {
  _BotGhostPainter({
    required this.path,
    required this.box,
    required this.color,
  });

  final Path path;

  /// The part of `path`'s plane that fills the canvas.
  final Rect box;

  final Color color;

  /// Each shape's outline, read once.
  static final Map<GhostShape, Path> _paths = {
    for (final shape in GhostShape.values) shape: _parse(ghostPath(shape)),
  };

  @override
  void paint(Canvas canvas, Size size) {
    canvas
      ..scale(size.width / this.box.width)
      ..translate(-this.box.left, -this.box.top)
      ..drawPath(this.path, Paint()..color = this.color);
  }

  @override
  bool shouldRepaint(_BotGhostPainter old) =>
      old.path != this.path || old.box != this.box || old.color != this.color;
}

/// A path of absolute M, L, Q, C and Z commands, as `_d` and `ghostPath`'s
/// have, each with one set of numbers.
Path _parse(String d) {
  final tokens = RegExp(
    r"[MLQCZ]|-?\d*\.?\d+",
  ).allMatches(d).map((m) => m[0]!).toList();
  var i = 0;
  double next() => double.parse(tokens[i++]);
  final path = Path();
  while (i < tokens.length) {
    switch (tokens[i++]) {
      case "M":
        path.moveTo(next(), next());
      case "L":
        path.lineTo(next(), next());
      case "Q":
        path.quadraticBezierTo(next(), next(), next(), next());
      case "C":
        path.cubicTo(next(), next(), next(), next(), next(), next());
      case "Z":
        path.close();
      case final command:
        throw FormatException("No such command in the ghost's path", command);
    }
  }
  return path;
}

/// `brand/lexe.bot/mark.svg`'s path.
const String _d =
    "M3.26 15.5Q3.77 11.88 5.63 8.76Q7.44 5.75 10.25 3.63Q13.06 1.51 16.45 0.61Q19.96 -0.33 23.59 0.18Q27.21 0.69 30.33 2.56Q33.34 4.36 35.46 7.18Q37.58 9.99 38.48 13.38Q39.42 16.89 38.91 20.51L35.85 42.3Q35.77 42.49 35.76 42.71Q35.75 42.99 35.71 43.29Q35.55 44.4 34.98 45.35Q34.43 46.27 33.57 46.92Q32.71 47.56 31.68 47.84Q30.6 48.13 29.5 47.97Q28.39 47.81 27.43 47.24Q26.51 46.69 25.87 45.83Q25.29 45.07 25.01 44.16Q24.97 44.05 24.92 43.94Q24.86 43.84 24.78 43.75Q24.71 43.66 24.62 43.58Q24.53 43.51 24.42 43.45Q24.32 43.4 24.2 43.36Q24.09 43.33 23.97 43.32Q23.85 43.31 23.74 43.32Q23.62 43.33 23.51 43.37Q23.26 43.44 23.07 43.62Q22.87 43.79 22.77 44.02Q22.63 44.32 22.46 44.6Q21.91 45.52 21.05 46.17Q20.19 46.81 19.16 47.09Q18.09 47.38 16.98 47.22Q15.87 47.06 14.92 46.49Q14 45.94 13.35 45.08Q12.7 44.23 12.43 43.19Q12.34 42.87 12.3 42.55Q12.28 42.43 12.24 42.32Q12.2 42.21 12.14 42.11Q12.08 42.01 12 41.92Q11.92 41.83 11.83 41.76Q11.73 41.69 11.63 41.64Q11.52 41.59 11.4 41.56Q11.29 41.53 11.17 41.52Q11.05 41.52 10.94 41.53Q10.68 41.57 10.46 41.71Q10.24 41.85 10.1 42.06Q9.58 42.86 8.81 43.44Q7.96 44.08 6.92 44.36Q5.85 44.65 4.74 44.49Q3.63 44.33 2.68 43.76Q1.76 43.21 1.11 42.35Q0.46 41.5 0.19 40.46Q-0.1 39.39 0.06 38.28Q0.1 37.98 0.17 37.71Q0.22 37.5 0.2 37.29L3.26 15.5ZM14.46 15.56C13.48 15.42 12.56 16.11 12.43 17.09L11.4 24.42C11.26 25.4 11.95 26.32 12.93 26.46L14.71 26.71C15.69 26.84 16.61 26.15 16.74 25.17L17.77 17.85C17.91 16.86 17.22 15.95 16.24 15.81L14.46 15.56ZM28.32 17.51C27.34 17.37 26.43 18.06 26.29 19.04L25.26 26.37C25.12 27.35 25.81 28.27 26.79 28.4L28.57 28.65C29.55 28.79 30.47 28.1 30.61 27.12L31.64 19.79C31.78 18.81 31.09 17.9 30.11 17.76L28.32 17.51Z";
